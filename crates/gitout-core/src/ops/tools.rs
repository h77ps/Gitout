//! External diff and merge tools.

use std::thread::{self, JoinHandle};

use crate::error::{Error, Result};
use crate::model::DiffTarget;
use crate::repo::Repo;

/// Hash of the empty tree: the "parent" of a root commit.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolKind {
    Diff,
    Merge,
}

impl Repo {
    /// The tool to use: `preferred` if given, else git's configuration. The
    /// `*.guitool` keys come first since this is a GUI; diff falls back to
    /// `merge.tool` like git itself does.
    /// Without one, git would fall back to a terminal tool such as vimdiff,
    /// which cannot work without a terminal, so this fails instead.
    pub(crate) fn resolve_tool(&self, kind: ToolKind, preferred: Option<&str>) -> Result<String> {
        if let Some(t) = preferred.map(str::trim).filter(|t| !t.is_empty()) {
            return Ok(t.to_string());
        }
        let keys: &[&str] = match kind {
            ToolKind::Diff => &["diff.guitool", "diff.tool", "merge.tool"],
            ToolKind::Merge => &["merge.guitool", "merge.tool"],
        };
        for key in keys {
            let out = self.cli().run_unchecked(&["config", "--get", key], None)?;
            let v = out.stdout.trim();
            if out.success && !v.is_empty() {
                return Ok(v.to_string());
            }
        }
        let (what, key) = match kind {
            ToolKind::Diff => ("diff", "diff.tool"),
            ToolKind::Merge => ("merge", "merge.tool"),
        };
        Err(Error::other(format!(
            "No {what} tool configured. Choose one in Settings, or run `git config --global {key} <tool>` (for example meld or kdiff3)."
        )))
    }

    /// Opens `path` in the external diff tool without waiting for it to close.
    /// The returned handle finishes when the tool exits.
    pub fn launch_difftool(
        &self,
        target: &DiffTarget,
        path: &str,
        tool: Option<&str>,
    ) -> Result<JoinHandle<Result<()>>> {
        let tool = self.resolve_tool(ToolKind::Diff, tool)?;
        let mut args: Vec<String> = vec![
            "difftool".into(),
            "--no-prompt".into(),
            // Report tools that fail to start (e.g. not installed).
            "--trust-exit-code".into(),
            format!("--tool={tool}"),
        ];
        match target {
            DiffTarget::Unstaged => {}
            DiffTarget::Staged => args.push("--cached".into()),
            DiffTarget::Commit(rev) => {
                let parent = self.commit_info(rev)?.parents.into_iter().next().unwrap_or_else(|| EMPTY_TREE.into());
                args.push(parent);
                args.push(rev.clone());
            }
            DiffTarget::Range { from, to } => {
                args.push(from.clone());
                args.push(to.clone());
            }
        }
        args.push("--".into());
        args.push(path.into());
        let cli = self.cli().clone();
        Ok(thread::spawn(move || {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            cli.run(&refs).map(|_| ())
        }))
    }
}
