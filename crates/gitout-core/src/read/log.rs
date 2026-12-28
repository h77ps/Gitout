use std::collections::HashMap;

use git2::{Commit, Sort};

use crate::error::Result;
use crate::graph;
use crate::model::{CommitInfo, LogData, RefKind, RefLabel};
use crate::read::lossy;
use crate::repo::Repo;

pub(crate) fn commit_info_from(c: &Commit) -> CommitInfo {
    let id = c.id().to_string();
    let author = c.author();
    let committer = c.committer();
    CommitInfo {
        short_id: id[..7.min(id.len())].to_string(),
        id,
        summary: c.summary_bytes().map(lossy).unwrap_or_default(),
        message: lossy(c.message_bytes()),
        author_name: lossy(author.name_bytes()),
        author_email: lossy(author.email_bytes()),
        author_time: author.when().seconds(),
        author_offset: author.when().offset_minutes(),
        committer_name: lossy(committer.name_bytes()),
        committer_email: lossy(committer.email_bytes()),
        committer_time: committer.when().seconds(),
        parents: c.parent_ids().map(|p| p.to_string()).collect(),
    }
}

impl Repo {
    /// History of all local branches, remote branches, tags and HEAD.
    pub fn log(&self, limit: usize) -> Result<LogData> {
        self.log_with(limit, true, None)
    }

    /// History of local branches, tags and HEAD, plus remote branches when `remotes` is set. Without
    /// them, commits only remote branches reach are left out, and so are remote branch labels.
    /// With `only` (`HEAD`, or a ref such as `refs/heads/feature`), only the history of that commit,
    /// and of its upstream when it is a local branch and `remotes` is set: other branches and tags only
    /// label its commits. A ref that does not exist is an error.
    pub fn log_with(&self, limit: usize, remotes: bool, only: Option<&str>) -> Result<LogData> {
        let repo = self.git2()?;
        let mut walk = repo.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
        let head_only = only.is_some();
        let mut any = false;
        match only {
            None | Some("HEAD") => {
                if let Ok(h) = repo.head()
                    && let Some(t) = h.target()
                {
                    walk.push(t)?;
                    any = true;
                }
            }
            Some(start) => {
                walk.push(repo.revparse_single(start)?.peel_to_commit()?.id())?;
                any = true;
            }
        }
        let mut labels: HashMap<String, Vec<RefLabel>> = HashMap::new();
        let head_ref = repo.head().ok().map(|h| lossy(h.name_bytes()));
        let detached = repo.head_detached().unwrap_or(false);
        // One local branch's history also shows its upstream's (e.g. origin/main after a fetch: the
        // commits to pull), as long as remote branches are shown.
        if remotes {
            let local = match only {
                Some("HEAD") if !detached => head_ref.as_deref().and_then(|r| r.strip_prefix("refs/heads/")),
                Some(r) => r.strip_prefix("refs/heads/"),
                None => None,
            };
            if let Some(name) = local
                && let Ok(branch) = repo.find_branch(name, git2::BranchType::Local)
                && let Ok(up) = branch.upstream()
                && let Ok(c) = up.get().peel_to_commit()
            {
                walk.push(c.id())?;
            }
        }

        for r in repo.references()? {
            let r = r?;
            let Ok(name) = r.name().map(str::to_string) else { continue };
            if r.symbolic_target_bytes().is_some() {
                continue;
            }
            let (kind, short) = if let Some(s) = name.strip_prefix("refs/heads/") {
                (RefKind::LocalBranch, s)
            } else if let Some(s) = name.strip_prefix("refs/remotes/") {
                if !remotes {
                    continue;
                }
                (RefKind::RemoteBranch, s)
            } else if let Some(s) = name.strip_prefix("refs/tags/") {
                (RefKind::Tag, s)
            } else {
                continue;
            };
            let Ok(commit) = r.peel_to_commit() else { continue };
            if !head_only {
                let _ = walk.push(commit.id());
                any = true;
            }
            labels.entry(commit.id().to_string()).or_default().push(RefLabel {
                name: short.to_string(),
                kind,
                is_head: !detached && head_ref.as_deref() == Some(name.as_str()),
            });
        }
        if detached
            && let Ok(h) = repo.head()
            && let Some(t) = h.target()
        {
            labels
                .entry(t.to_string())
                .or_default()
                .insert(0, RefLabel { name: "HEAD".into(), kind: RefKind::Head, is_head: true });
        }
        for v in labels.values_mut() {
            v.sort_by_key(|l| (!l.is_head, l.kind as u8, l.name.clone()));
        }
        if !any {
            return Ok(LogData::default());
        }

        let mut commits = Vec::new();
        let mut truncated = false;
        for oid in walk {
            if commits.len() >= limit {
                truncated = true;
                break;
            }
            let c = repo.find_commit(oid?)?;
            commits.push(commit_info_from(&c));
        }
        if head_only {
            // labels of commits that are not shown
            let shown: std::collections::HashSet<&str> = commits.iter().map(|c| c.id.as_str()).collect();
            labels.retain(|id, _| shown.contains(id.as_str()));
        }
        let graph = graph::compute(commits.iter().map(|c| (c.id.as_str(), c.parents.as_slice())));
        Ok(LogData { commits, graph, labels, truncated })
    }
}
