//! Whether the newest commit can be uncommitted.

use git2::{BranchType, Oid};

use crate::model::{RepoState, UncommitPlan};
use crate::repo::Repo;

impl Repo {
    /// Checks that `commit` can be uncommitted: it is what HEAD points at (the view may be out of
    /// date), no merge, rebase or similar is in progress, and it has exactly one parent. The error
    /// says why not, in words for the user. Pushed commits are allowed (the next push then needs
    /// force); the plan says where they are.
    pub fn uncommit_check(&self, commit: &str) -> Result<UncommitPlan, String> {
        let repo = self.git2().map_err(|e| e.to_string())?;
        match self.state().map_err(|e| e.to_string())? {
            RepoState::Clean => {}
            other => return Err(format!("{}: finish or abort it first.", other.describe())),
        }
        let head =
            repo.head().and_then(|h| h.peel_to_commit()).map_err(|_| "There is no commit to undo.".to_string())?;
        let id = Oid::from_str(commit).map_err(|e| e.to_string())?;
        if head.id() != id {
            return Err(format!(
                "{} is not the newest commit any more: only the commit HEAD points at can be uncommitted.",
                &commit[..commit.len().min(7)]
            ));
        }
        let parent = match head.parent_count() {
            0 => {
                return Err(
                    "This is the first commit of the repository: there is nothing before it to go back to.".into()
                );
            }
            1 => head.parent_id(0).map_err(|e| e.to_string())?,
            _ => {
                return Err("This is a merge commit: uncommitting it would lose which branches were merged. Use \
                            \"Reset current branch to here…\" on the commit before it instead."
                    .into());
            }
        };

        let mut pushed_to = Vec::new();
        for (b, _) in repo.branches(Some(BranchType::Remote)).map_err(|e| e.to_string())?.flatten() {
            let r = b.get();
            if r.symbolic_target_bytes().is_some() {
                continue;
            }
            if r.target().is_some_and(|t| t == id || repo.graph_descendant_of(t, id).unwrap_or(false)) {
                pushed_to.push(r.shorthand().unwrap_or("?").to_string());
            }
        }
        pushed_to.sort();

        Ok(UncommitPlan {
            commit: id.to_string(),
            parent: parent.to_string(),
            summary: super::lossy(head.summary_bytes().unwrap_or_default()),
            message: super::lossy(head.message_bytes()).trim_end().to_string(),
            pushed_to,
        })
    }
}
