//! Watches the working tree and git directory, triggering a refresh when
//! something relevant changes (e.g. commands run in a terminal).

use std::path::{Path, PathBuf};
use std::time::Duration;

use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, Debouncer, new_debouncer};

/// Files/directories inside a git dir whose change should trigger a refresh.
const GIT_TRIGGERS: &[&str] = &[
    "HEAD",
    "index",
    "refs",
    "packed-refs",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "rebase-merge",
    "rebase-apply",
    "FETCH_HEAD",
    "worktrees",
];

/// Decides whether a changed path should trigger a refresh.
pub fn is_relevant(path: &Path, workdir: &Path, git_dirs: &[PathBuf], ignored: &dyn Fn(&Path) -> bool) -> bool {
    if path.extension().is_some_and(|e| e == "lock") {
        return false;
    }
    for gd in git_dirs {
        if let Ok(rel) = path.strip_prefix(gd) {
            let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned());
            return match first {
                Some(f) => GIT_TRIGGERS.contains(&f.as_str()),
                None => false,
            };
        }
    }
    match path.strip_prefix(workdir) {
        Ok(rel) => {
            let in_dot_git = rel.components().next().is_some_and(|c| c.as_os_str() == ".git");
            !in_dot_git && !rel.as_os_str().is_empty() && !ignored(rel)
        }
        Err(_) => false,
    }
}

pub struct RepoWatcher {
    _debouncer: Debouncer<RecommendedWatcher>,
}

fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

impl RepoWatcher {
    pub fn start(workdir: &Path, on_change: impl Fn() + Send + 'static) -> Option<RepoWatcher> {
        let repo = gitout_core::git2::Repository::open(workdir).ok()?;
        let workdir = canon(workdir);
        let mut git_dirs = vec![canon(repo.path())];
        let common = canon(repo.commondir());
        if !git_dirs.contains(&common) {
            git_dirs.push(common);
        }
        let wd = workdir.clone();
        let gds = git_dirs.clone();
        let mut debouncer = new_debouncer(Duration::from_millis(300), move |res: DebounceEventResult| {
            let relevant = match res {
                Ok(DebouncedEventBatch::Rescan) => true,
                Ok(DebouncedEventBatch::Events(events)) => events
                    .iter()
                    .any(|e| is_relevant(&e.path, &wd, &gds, &|rel| repo.is_path_ignored(rel).unwrap_or(false))),
                Ok(_) => true,
                Err(_) => false,
            };
            if relevant {
                on_change();
            }
        })
        .ok()?;
        let w = debouncer.watcher();
        w.watch(&workdir, RecursiveMode::Recursive).ok()?;
        for gd in &git_dirs {
            if !gd.starts_with(&workdir) {
                let _ = w.watch(gd, RecursiveMode::Recursive);
            }
        }
        Some(RepoWatcher { _debouncer: debouncer })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(p: &str) -> bool {
        let wd = Path::new("/repo");
        let gds = vec![PathBuf::from("/repo/.git"), PathBuf::from("/main/.git")];
        is_relevant(Path::new(p), wd, &gds, &|rel| rel.starts_with("target"))
    }

    #[test]
    fn working_tree_changes_are_relevant() {
        assert!(check("/repo/src/main.rs"));
        assert!(check("/repo/README.md"));
    }

    #[test]
    fn ignored_and_lock_files_are_not() {
        assert!(!check("/repo/target/debug/x"));
        assert!(!check("/repo/.git/index.lock"));
        assert!(!check("/repo/src/file.lock"));
        assert!(!check("/elsewhere/file"));
        assert!(!check("/repo"));
    }

    #[test]
    fn git_dir_triggers() {
        assert!(check("/repo/.git/HEAD"));
        assert!(check("/repo/.git/index"));
        assert!(check("/repo/.git/refs/heads/main"));
        assert!(check("/main/.git/refs/stash"));
        assert!(check("/repo/.git/rebase-merge/done"));
        assert!(!check("/repo/.git/objects/ab/cdef"));
        assert!(!check("/repo/.git/logs/HEAD"));
        assert!(!check("/repo/.git/gitout/todo"));
        assert!(!check("/repo/.git"));
    }

    #[test]
    fn watcher_fires_on_change() {
        let d = tempfile::TempDir::new().unwrap();
        assert!(
            std::process::Command::new("git").args(["init", "-q"]).current_dir(d.path()).status().unwrap().success()
        );
        let (tx, rx) = crossbeam_channel::unbounded();
        let _w = RepoWatcher::start(d.path(), move || {
            let _ = tx.send(());
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(d.path().join("new.txt"), "x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
    }
}
