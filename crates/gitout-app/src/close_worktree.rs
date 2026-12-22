//! Closing the tab of a linked worktree: ask whether to remove the worktree too, unless the
//! user said to remember the answer (Settings > Closing a worktree's tab undoes that).

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use egui::RichText;
use gitout_core::Op;
use gitout_core::model::RepoSnapshot;
use serde::{Deserialize, Serialize};

use crate::theme;

/// What closing a worktree's tab does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseWorktree {
    /// Ask each time.
    #[default]
    Ask,
    /// Remove the worktree (one with changes still asks).
    Remove,
    /// Only close the tab.
    Keep,
}

impl CloseWorktree {
    pub const ALL: [CloseWorktree; 3] = [CloseWorktree::Ask, CloseWorktree::Remove, CloseWorktree::Keep];

    pub fn label(self) -> &'static str {
        match self {
            CloseWorktree::Ask => "Ask",
            CloseWorktree::Remove => "Remove the worktree",
            CloseWorktree::Keep => "Keep the worktree",
        }
    }
}

/// The linked worktree a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linked {
    pub path: PathBuf,
    /// The main worktree, where `git worktree remove` runs.
    pub main: PathBuf,
    /// Its branch, or "detached".
    pub branch: String,
    /// Uncommitted changes or untracked files, which removing throws away.
    pub dirty: bool,
    /// Why it is locked, when it is (git will not remove it).
    pub locked: Option<String>,
}

/// The linked worktree `snap` is of; `None` for a main worktree.
pub fn linked(snap: &RepoSnapshot) -> Option<Linked> {
    let me = snap.worktrees.iter().find(|w| w.is_current && !w.is_main)?;
    let main = snap.worktrees.iter().find(|w| w.is_main)?;
    Some(Linked {
        path: me.path.clone(),
        main: main.path.clone(),
        branch: me.branch.clone().unwrap_or_else(|| "detached".into()),
        dirty: !snap.status.is_clean(),
        locked: me.locked.clone(),
    })
}

/// What closing a tab does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    Close,
    Ask(Linked),
    /// Close and remove, as remembered.
    Remove(Linked),
}

pub fn plan(setting: CloseWorktree, snap: Option<&RepoSnapshot>) -> Plan {
    let Some(wt) = snap.and_then(linked) else { return Plan::Close };
    match setting {
        CloseWorktree::Keep => Plan::Close,
        // a remembered "remove" never throws away changes without asking
        CloseWorktree::Remove if !wt.dirty && wt.locked.is_none() => Plan::Remove(wt),
        CloseWorktree::Remove | CloseWorktree::Ask => Plan::Ask(wt),
    }
}

/// The open question, for the tab at `tab` (its path, as tabs can move while it is open).
#[derive(Debug, Clone)]
pub struct Prompt {
    pub tab: PathBuf,
    pub wt: Linked,
    pub remember: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Close the tab and remove the worktree (`force` when it has changes).
    Remove { force: bool },
    /// Only close the tab.
    Keep,
    /// Leave the tab open.
    Cancel,
}

impl Answer {
    /// The setting a remembered answer becomes.
    pub fn remembered(self) -> Option<CloseWorktree> {
        match self {
            Answer::Remove { .. } => Some(CloseWorktree::Remove),
            Answer::Keep => Some(CloseWorktree::Keep),
            Answer::Cancel => None,
        }
    }
}

/// Draws the question; returns the answer once one is given.
pub fn prompt_ui(ctx: &egui::Context, p: &mut Prompt) -> Option<Answer> {
    let mut answer = None;
    theme::modal(ctx, egui::Id::unique("close_worktree_prompt"), 460.0, |ui| {
        ui.heading("Remove this worktree?");
        ui.add_space(4.0);
        theme::dialog_body(ui, |ui| {
            ui.label(format!(
                "You are closing the worktree of {} at {}. Remove the worktree too? Its branch stays.",
                p.wt.branch,
                p.wt.path.display()
            ));
            if p.wt.dirty {
                ui.add_space(4.0);
                ui.colored_label(
                    theme::WARNING,
                    "It has uncommitted changes or untracked files: removing it throws them away.",
                );
            }
            if let Some(reason) = &p.wt.locked {
                ui.add_space(4.0);
                let why = if reason.is_empty() { String::new() } else { format!(" ({reason})") };
                ui.colored_label(theme::WARNING, format!("It is locked{why}: unlock it to remove it."));
            }
            ui.add_space(6.0);
            ui.checkbox(&mut p.remember, "Remember my choice")
                .on_hover_text("Change it later in View → Settings → Closing a worktree's tab");
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let (label, force) =
                if p.wt.dirty { ("Remove and lose the changes", true) } else { ("Remove worktree", false) };
            let remove = egui::Button::new(RichText::new(label).color(egui::Color32::WHITE)).fill(theme::DANGER);
            if ui.add_enabled(p.wt.locked.is_none(), remove).clicked() {
                answer = Some(Answer::Remove { force });
            }
            if ui.button("Keep worktree").on_hover_text("Only close the tab").clicked() {
                answer = Some(Answer::Keep);
            }
            if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(Answer::Cancel);
            }
        });
    });
    answer
}

/// The result of a removal running in the background.
pub type Removal = mpsc::Receiver<(PathBuf, Result<String, String>)>;

/// Removes the worktree at `path` from the repository whose main worktree is `main`, in the
/// background (the tab is already closed, so nothing of it holds the folder).
pub fn remove(main: &Path, path: &Path, force: bool) -> Removal {
    let (tx, rx) = mpsc::channel();
    let (main, path) = (main.to_path_buf(), path.to_path_buf());
    std::thread::spawn(move || {
        let op = Op::RemoveWorktree { path: path.clone(), force };
        let result = gitout_core::Repo::open(&main).and_then(|r| r.execute(&op)).map_err(|e| format!("{e:#}"));
        match &result {
            Ok(_) => log::info!("removed worktree {}", path.display()),
            Err(e) => log::warn!("could not remove worktree {}: {e}", path.display()),
        }
        let _ = tx.send((path, result));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitout_core::model::{ChangeKind, StatusEntry, WorktreeInfo};

    fn wt(path: &str, main: bool, current: bool) -> WorktreeInfo {
        WorktreeInfo {
            path: path.into(),
            head: None,
            branch: (!main).then(|| "feature".into()),
            is_main: main,
            is_current: current,
            bare: false,
            detached: false,
            locked: None,
            prunable: None,
        }
    }

    fn snap(in_linked: bool) -> RepoSnapshot {
        use gitout_core::model::{HeadInfo, RepoState, WorkingStatus};
        RepoSnapshot {
            workdir: if in_linked { "/repo-wt" } else { "/repo" }.into(),
            head: HeadInfo::default(),
            state: RepoState::Clean,
            status: WorkingStatus::default(),
            branches: vec![],
            remotes: vec![],
            tags: vec![],
            stashes: vec![],
            worktrees: vec![wt("/repo", true, !in_linked), wt("/repo-wt", false, in_linked)],
            submodules: vec![],
            group_rules: None,
        }
    }

    #[test]
    fn only_a_linked_worktree_asks() {
        assert_eq!(plan(CloseWorktree::Ask, None), Plan::Close, "still loading");
        assert_eq!(plan(CloseWorktree::Ask, Some(&snap(false))), Plan::Close, "the main worktree");
        let s = snap(true);
        let w = linked(&s).unwrap();
        assert_eq!(
            (w.path.as_path(), w.main.as_path(), w.branch.as_str()),
            (Path::new("/repo-wt"), Path::new("/repo"), "feature")
        );
        assert_eq!(plan(CloseWorktree::Ask, Some(&s)), Plan::Ask(w.clone()));
        assert_eq!(plan(CloseWorktree::Remove, Some(&s)), Plan::Remove(w.clone()), "remembered: no question");
        assert_eq!(plan(CloseWorktree::Keep, Some(&s)), Plan::Close);
    }

    #[test]
    fn a_remembered_remove_still_asks_before_losing_work() {
        let mut s = snap(true);
        s.status.unstaged.push(StatusEntry { path: "new.txt".into(), old_path: None, kind: ChangeKind::Untracked });
        assert!(matches!(plan(CloseWorktree::Remove, Some(&s)), Plan::Ask(w) if w.dirty));
        let mut s = snap(true);
        s.worktrees[1].locked = Some("usb".into());
        assert!(matches!(plan(CloseWorktree::Remove, Some(&s)), Plan::Ask(w) if w.locked.is_some()));
    }

    #[test]
    fn answers_that_are_remembered() {
        assert_eq!(Answer::Remove { force: true }.remembered(), Some(CloseWorktree::Remove));
        assert_eq!(Answer::Keep.remembered(), Some(CloseWorktree::Keep));
        assert_eq!(Answer::Cancel.remembered(), None, "nothing to remember");
        let json = serde_json::to_string(&CloseWorktree::Keep).unwrap();
        assert_eq!(serde_json::from_str::<CloseWorktree>(&json).unwrap(), CloseWorktree::Keep);
    }

    #[test]
    fn the_prompt_fits_and_shows_its_buttons() {
        for (dirty, remove) in [(false, "Remove worktree"), (true, "Remove and lose the changes")] {
            let mut p = Prompt {
                tab: "/repo-wt".into(),
                wt: Linked { dirty, ..linked(&snap(true)).unwrap() },
                remember: false,
            };
            crate::dialogs::tests::assert_fits(
                "close worktree",
                egui::vec2(420.0, 300.0),
                1.0,
                &[remove, "Keep worktree", "Cancel"],
                |ctx| {
                    prompt_ui(ctx, &mut p);
                },
            );
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    fn wait(rx: &Removal) -> Result<String, String> {
        rx.recv_timeout(std::time::Duration::from_secs(20)).expect("no result").1
    }

    #[test]
    fn removing_runs_from_the_main_worktree() {
        let dir = tempfile::TempDir::new().unwrap();
        let main = dir.path().join("repo");
        std::fs::create_dir(&main).unwrap();
        git(&main, &["init", "-q", "-b", "main"]);
        git(
            &main,
            &["-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "c"],
        );
        let wt = dir.path().join("repo-wt");
        git(&main, &["worktree", "add", "-q", "-b", "feature", wt.to_str().unwrap()]);

        std::fs::write(wt.join("new.txt"), "x").unwrap();
        assert!(wait(&remove(&main, &wt, false)).is_err(), "git keeps a worktree with changes");
        assert!(wt.exists());
        wait(&remove(&main, &wt, true)).unwrap();
        assert!(!wt.exists());
        let branches = std::process::Command::new("git")
            .args(["branch", "--list", "feature"])
            .current_dir(&main)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&branches.stdout).contains("feature"), "the branch stays");
    }

    #[test]
    fn a_tab_on_a_linked_worktree_is_seen_as_one() {
        let dir = tempfile::TempDir::new().unwrap();
        let main = dir.path().join("repo");
        std::fs::create_dir(&main).unwrap();
        let ctx = egui::Context::default();
        let main_tab = crate::views::repo::tests::tab_on_repo(&main, &ctx);
        let wt = dir.path().join("repo-wt");
        git(&main, &["worktree", "add", "-q", "-b", "feature", wt.to_str().unwrap()]);
        let mut tab = crate::tab::RepoTab::open(wt.clone(), &crate::settings::Settings::default(), &ctx).unwrap();
        let start = std::time::Instant::now();
        while tab.snapshot.is_none() {
            assert!(start.elapsed().as_secs() < 20, "no snapshot");
            std::thread::sleep(std::time::Duration::from_millis(20));
            tab.poll();
        }
        let w = linked(tab.snapshot.as_ref().unwrap()).expect("a linked worktree");
        assert_eq!(w.path.canonicalize().unwrap(), wt.canonicalize().unwrap());
        assert_eq!(w.main.canonicalize().unwrap(), main.canonicalize().unwrap());
        assert_eq!(w.branch, "feature");
        assert!(!w.dirty);
        assert_eq!(linked(main_tab.snapshot.as_ref().unwrap()), None, "the main worktree");
    }
}
