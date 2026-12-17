use git2::{Oid, Repository, Sort};

use crate::error::Result;
use crate::model::{CommitInfo, Comparison};
use crate::read::commit_info_from;
use crate::read::diff::{convert, opts};
use crate::repo::Repo;

/// Most commits listed per side of a comparison.
pub const MAX_COMPARE_COMMITS: usize = 1000;

/// Commits reachable from `from` but not from `hide`, newest first, plus the total count.
fn only_in(repo: &Repository, from: Oid, hide: Oid) -> Result<(Vec<CommitInfo>, usize)> {
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
    walk.push(from)?;
    walk.hide(hide)?;
    let mut out = Vec::new();
    let mut count = 0;
    for id in walk {
        let id = id?;
        count += 1;
        if out.len() < MAX_COMPARE_COMMITS {
            out.push(commit_info_from(&repo.find_commit(id)?));
        }
    }
    Ok((out, count))
}

impl Repo {
    /// Compares `other` against `base`: commits on each side, and the changes
    /// `other` would bring (diff from the merge base to `other`).
    pub fn compare(&self, base: &str, other: &str, context: u32) -> Result<Comparison> {
        let repo = self.git2()?;
        let b = repo.revparse_single(base)?.peel_to_commit()?;
        let o = repo.revparse_single(other)?.peel_to_commit()?;
        let merge_base = match repo.merge_base(b.id(), o.id()) {
            Ok(id) => Some(id),
            Err(e) if e.code() == git2::ErrorCode::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let (ahead, ahead_count) = only_in(&repo, o.id(), b.id())?;
        let (behind, behind_count) = only_in(&repo, b.id(), o.id())?;
        let from_tree = match merge_base {
            Some(id) => repo.find_commit(id)?.tree()?,
            None => b.tree()?,
        };
        let mut o_opts = opts(None, context);
        let mut diff = repo.diff_tree_to_tree(Some(&from_tree), Some(&o.tree()?), Some(&mut o_opts))?;
        diff.find_similar(None)?;
        Ok(Comparison {
            base: base.to_string(),
            other: other.to_string(),
            merge_base: merge_base.map(|id| id.to_string()),
            ahead,
            behind,
            ahead_count,
            behind_count,
            files: convert(&diff)?,
        })
    }
}
