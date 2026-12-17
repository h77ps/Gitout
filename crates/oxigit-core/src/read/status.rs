use std::collections::BTreeMap;

use git2::{Status, StatusOptions};

use crate::error::Result;
use crate::model::{ChangeKind, ConflictEntry, StatusEntry, WorkingStatus};
use crate::repo::Repo;

impl Repo {
    pub fn status(&self) -> Result<WorkingStatus> {
        let repo = self.git2()?;
        let mut opts = StatusOptions::new();
        opts.include_untracked(true)
            .recurse_untracked_dirs(true)
            .renames_head_to_index(true)
            .include_ignored(false)
            .exclude_submodules(false);
        let statuses = repo.statuses(Some(&mut opts))?;
        let mut out = WorkingStatus::default();

        for e in statuses.iter() {
            let s = e.status();
            let path = e.path().unwrap_or_default().to_string();
            if s.is_conflicted() {
                continue; // collected from the index below for side info
            }
            let staged = if s.contains(Status::INDEX_NEW) {
                Some(ChangeKind::Added)
            } else if s.contains(Status::INDEX_MODIFIED) {
                Some(ChangeKind::Modified)
            } else if s.contains(Status::INDEX_DELETED) {
                Some(ChangeKind::Deleted)
            } else if s.contains(Status::INDEX_RENAMED) {
                Some(ChangeKind::Renamed)
            } else if s.contains(Status::INDEX_TYPECHANGE) {
                Some(ChangeKind::TypeChange)
            } else {
                None
            };
            if let Some(kind) = staged {
                let (path, old_path) = match e.head_to_index() {
                    Some(d) if kind == ChangeKind::Renamed => (
                        d.new_file().path().map(|p| p.to_string_lossy().into_owned()).unwrap_or(path.clone()),
                        d.old_file().path().map(|p| p.to_string_lossy().into_owned()),
                    ),
                    _ => (path.clone(), None),
                };
                out.staged.push(StatusEntry { path, old_path, kind });
            }
            let unstaged = if s.contains(Status::WT_NEW) {
                Some(ChangeKind::Untracked)
            } else if s.contains(Status::WT_MODIFIED) {
                Some(ChangeKind::Modified)
            } else if s.contains(Status::WT_DELETED) {
                Some(ChangeKind::Deleted)
            } else if s.contains(Status::WT_RENAMED) {
                Some(ChangeKind::Renamed)
            } else if s.contains(Status::WT_TYPECHANGE) {
                Some(ChangeKind::TypeChange)
            } else {
                None
            };
            if let Some(kind) = unstaged {
                out.unstaged.push(StatusEntry { path, old_path: None, kind });
            }
        }

        let index = repo.index()?;
        if index.has_conflicts() {
            let mut map: BTreeMap<String, ConflictEntry> = BTreeMap::new();
            for c in index.conflicts()? {
                let c = c?;
                let path = [&c.our, &c.their, &c.ancestor]
                    .iter()
                    .find_map(|e| e.as_ref())
                    .map(|e| String::from_utf8_lossy(&e.path).into_owned())
                    .unwrap_or_default();
                map.insert(
                    path.clone(),
                    ConflictEntry {
                        path,
                        ancestor: c.ancestor.is_some(),
                        ours: c.our.is_some(),
                        theirs: c.their.is_some(),
                    },
                );
            }
            out.conflicted = map.into_values().collect();
        }

        out.staged.sort_by(|a, b| a.path.cmp(&b.path));
        out.unstaged.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }
}
