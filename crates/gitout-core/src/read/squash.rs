//! Whether a set of commits can be squashed into one, and how.

use std::collections::HashSet;

use git2::{BranchType, Oid};

use crate::model::{RepoState, SquashPlan};
use crate::repo::Repo;

fn short(id: Oid) -> String {
    id.to_string()[..7].to_string()
}

impl Repo {
    /// Checks that `commits` (any order) can be squashed into one commit: at least two, an
    /// unbroken run on the checked-out branch with no merges in or after it, none on another local
    /// branch, and all written by you (`user.email`). The error says why not, in words for the user.
    /// Pushed commits are allowed (the next push then needs force); the plan says where they are.
    pub fn squash_check(&self, commits: &[String]) -> Result<SquashPlan, String> {
        let repo = self.git2().map_err(|e| e.to_string())?;
        let wanted: HashSet<Oid> = commits.iter().filter_map(|c| Oid::from_str(c).ok()).collect();
        if wanted.len() < 2 {
            return Err("Select at least two commits to squash.".into());
        }
        match self.state().map_err(|e| e.to_string())? {
            RepoState::Clean => {}
            other => return Err(format!("{}: finish or abort it first.", other.describe())),
        }
        let head = repo.head().map_err(|e| e.to_string())?;
        if !head.is_branch() {
            return Err("Check out a branch first: squashing rewrites a branch, and HEAD is detached.".into());
        }
        let branch = head.shorthand().unwrap_or("HEAD").to_string();
        let branch_ref = head.name().unwrap_or_default().to_string();

        // the branch's first-parent line, newest first, as far back as the oldest selected commit
        let mut chain = Vec::new();
        let mut found = 0;
        let mut commit = head.peel_to_commit().map_err(|e| e.to_string())?;
        loop {
            chain.push(commit.clone());
            if wanted.contains(&commit.id()) {
                found += 1;
                if found == wanted.len() {
                    break;
                }
            }
            match commit.parent(0) {
                Ok(p) => commit = p,
                Err(_) => break,
            }
        }
        let positions: Vec<usize> =
            chain.iter().enumerate().filter(|(_, c)| wanted.contains(&c.id())).map(|(i, _)| i).collect();
        if positions.len() < wanted.len() {
            let missing = wanted.iter().find(|id| !chain.iter().any(|c| c.id() == **id)).copied();
            let which = missing.map(short).unwrap_or_default();
            return Err(format!(
                "{which} is not on {branch}: only commits of the branch you have checked out can be squashed."
            ));
        }
        let (newest, oldest) = (positions[0], positions[positions.len() - 1]);
        if oldest - newest + 1 != positions.len() {
            return Err(format!(
                "The selected commits must be next to each other on {branch}: select the ones in between too."
            ));
        }
        for (i, c) in chain[..=oldest].iter().enumerate() {
            if c.parent_count() > 1 {
                return Err(if i >= newest {
                    format!("{} is a merge commit: merge commits can't be squashed.", short(c.id()))
                } else {
                    format!(
                        "A merge commit ({}) comes after the selected commits: squashing would flatten it.",
                        short(c.id())
                    )
                });
            }
        }

        // shared with another local branch, or pushed: any other branch that contains part of the
        // run contains its oldest commit
        let oldest_id = chain[oldest].id();
        let contains = |target: Option<Oid>| {
            target.is_some_and(|t| t == oldest_id || repo.graph_descendant_of(t, oldest_id).unwrap_or(false))
        };
        let mut pushed_to = Vec::new();
        for kind in [BranchType::Local, BranchType::Remote] {
            for (b, _) in repo.branches(Some(kind)).map_err(|e| e.to_string())?.flatten() {
                let r = b.get();
                if r.symbolic_target_bytes().is_some() || r.name().ok() == Some(branch_ref.as_str()) {
                    continue;
                }
                if contains(r.target()) {
                    let name = r.shorthand().unwrap_or("?").to_string();
                    match kind {
                        BranchType::Local => {
                            return Err(format!(
                                "{} is also on the branch {name}: squash only commits that are just on {branch}.",
                                short(oldest_id)
                            ));
                        }
                        BranchType::Remote => pushed_to.push(name),
                    }
                }
            }
        }
        pushed_to.sort();

        if let Ok(me) = repo.config().and_then(|c| c.get_string("user.email")) {
            for c in &chain[newest..=oldest] {
                let author = c.author();
                let email = author.email().unwrap_or_default();
                if !email.eq_ignore_ascii_case(me.trim()) {
                    return Err(format!(
                        "{} was written by {} <{email}>: squash only your own commits.",
                        short(c.id()),
                        author.name().unwrap_or("someone else")
                    ));
                }
            }
        }

        Ok(SquashPlan {
            oldest: oldest_id.to_string(),
            newest: chain[newest].id().to_string(),
            parent: chain[oldest].parent_id(0).ok().map(|p| p.to_string()),
            at_head: newest == 0,
            pushed_to,
        })
    }
}
