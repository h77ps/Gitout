//! The reflog: where a ref (usually HEAD) has pointed, newest first.

use crate::error::Result;
use crate::model::ReflogEntry;
use crate::repo::Repo;

impl Repo {
    /// Up to `limit` entries of `name`'s reflog, newest first; empty when it has none.
    pub fn reflog(&self, name: &str, limit: usize) -> Result<Vec<ReflogEntry>> {
        let repo = self.git2()?;
        let Ok(log) = repo.reflog(name) else { return Ok(Vec::new()) };
        Ok(log
            .iter()
            .take(limit)
            .map(|e| {
                let id = e.id_new();
                let commit = repo.find_commit(id).ok();
                ReflogEntry {
                    id: id.to_string(),
                    message: e.message().ok().flatten().unwrap_or("").to_string(),
                    time: e.committer().when().seconds(),
                    summary: commit
                        .as_ref()
                        .and_then(|c| c.summary().ok().flatten().map(str::to_string))
                        .unwrap_or_default(),
                    exists: commit.is_some(),
                }
            })
            .collect())
    }
}
