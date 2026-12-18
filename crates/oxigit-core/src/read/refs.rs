use git2::{BranchType, RepositoryState};

use crate::error::Result;
use crate::model::{BranchInfo, CommitInfo, HeadInfo, RemoteInfo, RepoState, StashEntry, TagInfo};
use crate::read::{commit_info_from, lossy};
use crate::repo::Repo;

impl Repo {
    pub fn head(&self) -> Result<HeadInfo> {
        let repo = self.git2()?;
        match repo.head() {
            Ok(h) => {
                let detached = repo.head_detached()?;
                Ok(HeadInfo {
                    branch: if detached { None } else { h.shorthand().ok().map(str::to_string) },
                    commit: h.target().map(|o| o.to_string()),
                    detached,
                    unborn: false,
                })
            }
            Err(e) if e.code() == git2::ErrorCode::UnbornBranch || e.code() == git2::ErrorCode::NotFound => {
                let head = repo.find_reference("HEAD")?;
                let branch = head.symbolic_target_bytes().map(|t| {
                    let t = lossy(t);
                    t.strip_prefix("refs/heads/").map(str::to_string).unwrap_or(t)
                });
                Ok(HeadInfo { branch, commit: None, detached: false, unborn: true })
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn state(&self) -> Result<RepoState> {
        let repo = self.git2()?;
        Ok(match repo.state() {
            RepositoryState::Clean => RepoState::Clean,
            RepositoryState::Merge => RepoState::Merging,
            RepositoryState::Revert | RepositoryState::RevertSequence => RepoState::Reverting,
            RepositoryState::CherryPick | RepositoryState::CherryPickSequence => RepoState::CherryPicking,
            RepositoryState::Bisect => RepoState::Bisecting,
            RepositoryState::Rebase | RepositoryState::RebaseMerge => RepoState::Rebasing { interactive: false },
            RepositoryState::RebaseInteractive => RepoState::Rebasing { interactive: true },
            RepositoryState::ApplyMailbox | RepositoryState::ApplyMailboxOrRebase => RepoState::ApplyMailbox,
        })
    }

    pub fn commit_info(&self, rev: &str) -> Result<CommitInfo> {
        let repo = self.git2()?;
        let c = repo.revparse_single(rev)?.peel_to_commit()?;
        Ok(commit_info_from(&c))
    }

    pub fn branches(&self) -> Result<Vec<BranchInfo>> {
        let repo = self.git2()?;
        let switched = last_switches(&repo);
        let mut out = Vec::new();
        for b in repo.branches(Some(BranchType::Local))? {
            let (b, _) = b?;
            let name = match b.name()? {
                Some(n) => n.to_string(),
                None => continue,
            };
            let reference = b.get();
            let target = reference.target();
            let summary = target
                .and_then(|t| repo.find_commit(t).ok())
                .and_then(|c| c.summary_bytes().map(lossy))
                .unwrap_or_default();
            let (upstream, ahead, behind) = match b.upstream() {
                Ok(u) => {
                    let uname = u.name()?.map(str::to_string);
                    let (a, bh) = match (target, u.get().target()) {
                        (Some(l), Some(r)) => repo.graph_ahead_behind(l, r)?,
                        _ => (0, 0),
                    };
                    (uname, a, bh)
                }
                Err(_) => (None, 0, 0),
            };
            let full_ref = reference.name().unwrap_or_default().to_string();
            let moved = repo.reflog(&full_ref).ok().and_then(|log| log.get(0).map(|e| e.committer().when().seconds()));
            let last_used = match (switched.get(&name).copied(), moved) {
                (None, None) => target.and_then(|t| repo.find_commit(t).ok()).map(|c| c.time().seconds()).unwrap_or(0),
                (a, b) => a.max(b).unwrap_or(0),
            };
            out.push(BranchInfo {
                last_used,
                full_ref,
                is_head: b.is_head(),
                name,
                upstream,
                ahead,
                behind,
                target: target.map(|t| t.to_string()).unwrap_or_default(),
                summary,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    pub fn remotes(&self) -> Result<Vec<RemoteInfo>> {
        let repo = self.git2()?;
        let mut remotes: Vec<RemoteInfo> = Vec::new();
        for name in repo.remotes()?.iter().flatten().flatten() {
            let url = repo.find_remote(name).ok().and_then(|r| r.url().ok().map(str::to_string)).unwrap_or_default();
            remotes.push(RemoteInfo { name: name.to_string(), url, branches: Vec::new() });
        }
        for b in repo.branches(Some(BranchType::Remote))? {
            let (b, _) = b?;
            let Some(name) = b.name()?.map(str::to_string) else { continue };
            let reference = b.get();
            if reference.symbolic_target_bytes().is_some() || name.ends_with("/HEAD") {
                continue;
            }
            // longest matching remote name (remote names may contain '/')
            let Some(remote) =
                remotes.iter_mut().filter(|r| name.starts_with(&format!("{}/", r.name))).max_by_key(|r| r.name.len())
            else {
                continue;
            };
            let target = reference.target();
            let summary = target
                .and_then(|t| repo.find_commit(t).ok())
                .and_then(|c| c.summary_bytes().map(lossy))
                .unwrap_or_default();
            remote.branches.push(BranchInfo {
                last_used: 0,
                full_ref: reference.name().unwrap_or_default().to_string(),
                is_head: false,
                name,
                upstream: None,
                ahead: 0,
                behind: 0,
                target: target.map(|t| t.to_string()).unwrap_or_default(),
                summary,
            });
        }
        for r in &mut remotes {
            r.branches.sort_by(|a, b| a.name.cmp(&b.name));
        }
        Ok(remotes)
    }

    pub fn tags(&self) -> Result<Vec<TagInfo>> {
        let repo = self.git2()?;
        let mut out = Vec::new();
        for name in repo.tag_names(None)?.iter().flatten().flatten() {
            let Ok(reference) = repo.find_reference(&format!("refs/tags/{name}")) else { continue };
            let Some(oid) = reference.target() else { continue };
            let (annotated, message) = match repo.find_tag(oid) {
                Ok(tag) => (true, tag.message_bytes().map(|m| lossy(m).trim_end().to_string())),
                Err(_) => (false, None),
            };
            let target = match reference.peel_to_commit() {
                Ok(c) => c.id().to_string(),
                Err(_) => oid.to_string(),
            };
            out.push(TagInfo { name: name.to_string(), target, annotated, message });
        }
        Ok(out)
    }

    pub fn stashes(&self) -> Result<Vec<StashEntry>> {
        let mut repo = self.git2()?;
        let mut out = Vec::new();
        repo.stash_foreach(|index, message, oid| {
            out.push(StashEntry { index, message: message.to_string(), id: oid.to_string() });
            true
        })?;
        Ok(out)
    }
}

/// How many HEAD reflog entries to read for branch switches.
const SWITCHES_SCANNED: usize = 2000;

/// For each branch name, the last time HEAD's reflog shows a checkout to it or away from it.
fn last_switches(repo: &git2::Repository) -> std::collections::HashMap<String, i64> {
    let mut out = std::collections::HashMap::new();
    let Ok(log) = repo.reflog("HEAD") else { return out };
    for e in log.iter().take(SWITCHES_SCANNED) {
        let Some(msg) = e.message().ok().flatten() else { continue };
        let Some(rest) = msg.strip_prefix("checkout: moving from ") else { continue };
        let Some((from, to)) = rest.split_once(" to ") else { continue };
        let when = e.committer().when().seconds();
        for name in [from, to] {
            // newest first: the first time seen is the latest
            out.entry(name.to_string()).or_insert(when);
        }
    }
    out
}
