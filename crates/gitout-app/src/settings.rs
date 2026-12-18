use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::worker::Options;

pub const MAX_RECENT: usize = 15;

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
    pub pull_rebase: bool,
    pub fetch_prune: bool,
    /// External diff tool name (as in `git difftool --tool`); empty uses git config.
    pub diff_tool: String,
    /// External merge tool name; empty uses git config.
    pub merge_tool: String,
    /// Show working-copy changes grouped by folder instead of as a flat list.
    pub changes_tree: bool,
    /// Show diff panes side by side instead of unified.
    pub diff_side_by_side: bool,
    /// Wrap long lines in diffs instead of scrolling sideways.
    pub diff_wrap: bool,
    /// Include remote branches (their commits and labels) in history.
    pub history_remotes: bool,
    /// Command line of the shell new terminals run; empty uses the system's default shell.
    pub terminal_shell: String,
    /// What double-clicking a file in Changes does.
    pub file_double_click: FileDoubleClick,
    /// Command that opens a repository in an editor or IDE; empty uses `editor::DEFAULT`.
    pub editor: String,
    /// Favorite branches, keyed by the repository's main worktree path.
    pub favorite_branches: BTreeMap<String, BTreeSet<String>>,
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
            pull_rebase: false,
            fetch_prune: true,
            diff_tool: String::new(),
            merge_tool: String::new(),
            changes_tree: false,
            diff_side_by_side: false,
            diff_wrap: false,
            history_remotes: true,
            terminal_shell: String::new(),
            file_double_click: FileDoubleClick::default(),
            editor: String::new(),
            favorite_branches: BTreeMap::new(),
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

    pub fn worker_options(&self) -> Options {
        Options {
            log_limit: self.log_limit,
            log_remotes: self.history_remotes,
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
    fn deserializes_missing_fields_with_defaults() {
        let s: Settings = serde_json::from_str(r#"{"dark": false}"#).unwrap();
        assert!(!s.dark);
        assert_eq!(s.context_lines, 3);
    }
}
