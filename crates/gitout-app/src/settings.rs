use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::change_groups::WorktreeGroups;
use crate::close_worktree::CloseWorktree;
use crate::dialogs::WorktreeMode;
use crate::worker::Options;

pub const MAX_RECENT: usize = 15;
/// How many change-group names are kept for reuse.
pub const MAX_GROUP_NAMES: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Asked once whether to move git's difftool/mergetool from the old name (Oxigit) to Gitout.
    pub old_tools_offered: bool,
    pub recent: Vec<PathBuf>,
    pub open_tabs: Vec<PathBuf>,
    /// Tabs that stay open (grouped on the left) until unpinned.
    pub pinned_tabs: BTreeSet<PathBuf>,
    pub active_tab: usize,
    pub dark: bool,
    pub zoom: f32,
    pub context_lines: u32,
    pub log_limit: usize,
    pub highlight: bool,
    pub show_command_log: bool,
    /// How the Pull button brings in the upstream's commits.
    pub pull_mode: PullMode,
    pub fetch_prune: bool,
    /// External diff tool name (as in `git difftool --tool`); empty uses git config.
    pub diff_tool: String,
    /// External merge tool name; empty uses git config.
    pub merge_tool: String,
    /// Show working-copy changes grouped by folder instead of as a flat list.
    pub changes_tree: bool,
    /// Show the files a commit (or a comparison) changed grouped by folder instead of as a flat list.
    pub commit_files_tree: bool,
    /// Show diff panes side by side instead of unified.
    pub diff_side_by_side: bool,
    /// Wrap long lines in diffs instead of scrolling sideways.
    pub diff_wrap: bool,
    /// Include remote branches (their commits and labels) in history.
    pub history_remotes: bool,
    /// Show only the history of HEAD (the current branch) instead of every branch.
    pub history_head_only: bool,
    /// Command line of the shell new terminals run; empty uses the system's default shell.
    pub terminal_shell: String,
    /// What double-clicking a file in Changes does.
    pub file_double_click: FileDoubleClick,
    /// Command that opens a repository or a file in an editor or IDE; empty uses `editor::DEFAULT`.
    pub editor: String,
    /// Favorite branches, keyed by the repository's main worktree path.
    pub favorite_branches: BTreeMap<String, BTreeSet<String>>,
    /// Split the Changes view into change groups that are committed one at a time.
    pub change_groups: bool,
    /// Change-group names used before, most recent first, offered again in every repository.
    pub group_names: Vec<String>,
    /// Change groups made in the app, keyed by worktree path.
    pub worktree_groups: BTreeMap<String, WorktreeGroups>,
    /// How the last worktree was added (new branch, existing branch, detached); the dialog starts there.
    pub worktree_mode: WorktreeMode,
    /// What closing the tab of a linked worktree does: ask, or a remembered answer.
    pub close_worktree: CloseWorktree,
    /// Ask GitHub for a newer version when Gitout starts.
    pub check_updates: bool,
    /// A version the user chose to skip: not offered on startup (Check for updates still shows it).
    pub skipped_version: String,
}

/// What double-clicking a file in the Changes lists does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FileDoubleClick {
    /// Stage an unstaged file, unstage a staged one.
    #[default]
    ToggleStaged,
    /// Open it in the built-in diff tool.
    DiffTool,
    Nothing,
}

impl FileDoubleClick {
    pub const ALL: [FileDoubleClick; 3] =
        [FileDoubleClick::ToggleStaged, FileDoubleClick::DiffTool, FileDoubleClick::Nothing];

    pub fn label(self) -> &'static str {
        match self {
            FileDoubleClick::ToggleStaged => "Stage / unstage it",
            FileDoubleClick::DiffTool => "Open it in the diff tool",
            FileDoubleClick::Nothing => "Nothing",
        }
    }
}

/// How Pull integrates the upstream branch's commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PullMode {
    /// Replay local commits on top of the upstream's (`git pull --rebase`).
    #[default]
    Rebase,
    /// Merge the upstream into the local branch (`git pull --no-rebase`).
    Merge,
}

impl PullMode {
    pub const ALL: [PullMode; 2] = [PullMode::Rebase, PullMode::Merge];

    pub fn label(self) -> &'static str {
        match self {
            PullMode::Rebase => "Rebase",
            PullMode::Merge => "Merge",
        }
    }

    pub fn rebase(self) -> bool {
        self == PullMode::Rebase
    }
}

/// A tool setting as an override: `None` when empty, so git config decides.
pub fn tool(name: &str) -> Option<String> {
    Some(name.trim().to_string()).filter(|t| !t.is_empty())
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            old_tools_offered: false,
            recent: Vec::new(),
            open_tabs: Vec::new(),
            pinned_tabs: BTreeSet::new(),
            active_tab: 0,
            dark: true,
            zoom: 1.0,
            context_lines: 3,
            log_limit: 5000,
            highlight: true,
            show_command_log: false,
            pull_mode: PullMode::default(),
            fetch_prune: true,
            diff_tool: String::new(),
            merge_tool: String::new(),
            changes_tree: false,
            commit_files_tree: false,
            diff_side_by_side: false,
            diff_wrap: false,
            history_remotes: true,
            history_head_only: true,
            terminal_shell: String::new(),
            file_double_click: FileDoubleClick::default(),
            editor: String::new(),
            favorite_branches: BTreeMap::new(),
            change_groups: false,
            group_names: Vec::new(),
            worktree_groups: BTreeMap::new(),
            worktree_mode: WorktreeMode::default(),
            close_worktree: CloseWorktree::default(),
            check_updates: true,
            skipped_version: String::new(),
        }
    }
}

impl Settings {
    /// Moves `path` to the front of the recent list.
    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }

    /// The favorite branches of the repository whose main worktree is `repo`.
    pub fn favorites(&self, repo: &Path) -> Option<&BTreeSet<String>> {
        self.favorite_branches.get(&*repo.to_string_lossy())
    }

    /// Adds or removes a favorite branch.
    pub fn toggle_favorite(&mut self, repo: &Path, branch: &str) {
        let key = repo.to_string_lossy().into_owned();
        let set = self.favorite_branches.entry(key.clone()).or_default();
        if !set.remove(branch) {
            set.insert(branch.to_string());
        }
        if set.is_empty() {
            self.favorite_branches.remove(&key);
        }
    }

    /// The change groups of the worktree at `workdir`.
    pub fn groups(&self, workdir: &Path) -> Option<&WorktreeGroups> {
        self.worktree_groups.get(&*workdir.to_string_lossy())
    }

    /// Changes the change groups of the worktree at `workdir`; an entry left empty is removed.
    pub fn edit_groups<R>(&mut self, workdir: &Path, f: impl FnOnce(&mut WorktreeGroups) -> R) -> R {
        let key = workdir.to_string_lossy().into_owned();
        let wt = self.worktree_groups.entry(key.clone()).or_default();
        let r = f(wt);
        if wt.is_empty() {
            self.worktree_groups.remove(&key);
        }
        r
    }

    /// Moves `name` to the front of the reusable group names.
    pub fn remember_group_name(&mut self, name: &str) {
        self.group_names.retain(|n| n != name);
        self.group_names.insert(0, name.to_string());
        self.group_names.truncate(MAX_GROUP_NAMES);
    }

    pub fn worker_options(&self) -> Options {
        Options {
            log_limit: self.log_limit,
            log_remotes: self.history_remotes,
            log_head_only: self.history_head_only,
            context_lines: self.context_lines,
            dark: self.dark,
            highlight: self.highlight,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_is_deduped_and_capped() {
        let mut s = Settings::default();
        for i in 0..20 {
            s.add_recent(Path::new(&format!("/r{i}")));
        }
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], PathBuf::from("/r19"));
        s.add_recent(Path::new("/r10"));
        assert_eq!(s.recent[0], PathBuf::from("/r10"));
        assert_eq!(s.recent.iter().filter(|p| p.as_path() == Path::new("/r10")).count(), 1);
    }

    #[test]
    fn the_commit_files_layout_is_saved_and_older_settings_default_to_a_list() {
        let s = Settings { commit_files_tree: true, ..Settings::default() };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.commit_files_tree);
        let old: Settings = serde_json::from_str(r#"{"changes_tree": true}"#).unwrap();
        assert!(old.changes_tree && !old.commit_files_tree);
    }

    #[test]
    fn favorites_toggle_per_repo_and_round_trip() {
        let mut s = Settings::default();
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        s.toggle_favorite(a, "main");
        s.toggle_favorite(a, "dev");
        s.toggle_favorite(b, "x");
        assert_eq!(s.favorites(a).unwrap().iter().collect::<Vec<_>>(), ["dev", "main"]);
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        s.toggle_favorite(b, "x");
        assert!(s.favorites(b).is_none() && !s.favorite_branches.contains_key("/b"));
        s.toggle_favorite(a, "dev");
        assert_eq!(s.favorites(a).unwrap().len(), 1);
    }

    #[test]
    fn change_groups_are_per_worktree_and_round_trip() {
        let mut s = Settings::default();
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        s.edit_groups(a, |g| g.assign(&["x.rs".into()], Some("Back end")));
        s.edit_groups(b, |g| g.add_group("DB"));
        assert_eq!(s.groups(a).unwrap().groups, ["Back end"]);
        assert_eq!(s.groups(b).unwrap().groups, ["DB"]);
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        s.edit_groups(b, |g| g.delete("DB"));
        assert!(s.groups(b).is_none(), "an empty entry is dropped");
    }

    #[test]
    fn group_names_are_deduped_most_recent_first_and_capped() {
        let mut s = Settings::default();
        for i in 0..40 {
            s.remember_group_name(&format!("g{i}"));
        }
        assert_eq!(s.group_names.len(), MAX_GROUP_NAMES);
        s.remember_group_name("g20");
        assert_eq!(s.group_names[0], "g20");
        assert_eq!(s.group_names.iter().filter(|n| *n == "g20").count(), 1);
    }

    #[test]
    fn pull_mode_round_trips_and_replaces_the_old_checkbox() {
        for mode in PullMode::ALL {
            let s = Settings { pull_mode: mode, ..Settings::default() };
            let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(back.pull_mode, mode);
        }
        // settings saved before the choice existed had a checkbox, off unless changed: they get the default
        let old: Settings = serde_json::from_str(r#"{"pull_rebase": false}"#).unwrap();
        assert_eq!(old.pull_mode, PullMode::Rebase);
        assert!(PullMode::Rebase.rebase() && !PullMode::Merge.rebase());
    }

    #[test]
    fn deserializes_missing_fields_with_defaults() {
        let s: Settings = serde_json::from_str(r#"{"dark": false}"#).unwrap();
        assert!(!s.dark);
        assert_eq!(s.context_lines, 3);
        assert!(!s.change_groups, "change groups are off unless switched on");
        assert!(s.history_head_only, "history shows HEAD's history unless switched");
        assert_eq!(s.pull_mode, PullMode::Rebase, "pull rebases unless switched");
    }
}
