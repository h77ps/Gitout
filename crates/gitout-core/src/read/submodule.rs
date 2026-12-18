use git2::{SubmoduleIgnore, SubmoduleStatus};

use crate::error::Result;
use crate::model::{SubmoduleInfo, SubmoduleState};
use crate::repo::Repo;

impl Repo {
    /// The project's own submodules (nested ones are reached through these).
    pub fn submodules(&self) -> Result<Vec<SubmoduleInfo>> {
        if !self.workdir().join(".gitmodules").exists() {
            return Ok(Vec::new());
        }
        let repo = self.git2()?;
        let mut out = Vec::new();
        for sm in repo.submodules()? {
            // still in HEAD but its removal is staged
            if sm.index_id().is_none() {
                continue;
            }
            let name = sm.name().unwrap_or_default().to_string();
            let status = repo.submodule_status(&name, SubmoduleIgnore::Untracked).unwrap_or(SubmoduleStatus::empty());
            let state = if status.contains(SubmoduleStatus::WD_UNINITIALIZED) || sm.workdir_id().is_none() {
                SubmoduleState::Uninitialized
            } else if status.intersects(SubmoduleStatus::WD_INDEX_MODIFIED | SubmoduleStatus::WD_WD_MODIFIED) {
                SubmoduleState::Modified
            } else if status.contains(SubmoduleStatus::WD_MODIFIED) {
                SubmoduleState::OutOfDate
            } else {
                SubmoduleState::UpToDate
            };
            out.push(SubmoduleInfo {
                name,
                path: sm.path().to_string_lossy().replace('\\', "/"),
                url: sm.url().ok().flatten().map(str::to_string),
                recorded: sm.index_id().map(|i| i.to_string()),
                head: sm.workdir_id().map(|i| i.to_string()),
                state,
            });
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }
}
