use git2::{Delta, Diff, DiffOptions, Patch};

use crate::error::Result;
use crate::model::{ChangeKind, DiffLine, FileDiff, Hunk, LineKind};
use crate::repo::Repo;

/// Files with more diff lines than this are truncated.
pub const MAX_DIFF_LINES: usize = 50_000;

pub(crate) fn opts(path: Option<&str>, context: u32) -> DiffOptions {
    let mut o = DiffOptions::new();
    o.context_lines(context).include_typechange(true);
    if let Some(p) = path {
        o.pathspec(p).disable_pathspec_match(true);
    }
    o
}

fn kind(d: Delta) -> ChangeKind {
    match d {
        Delta::Added => ChangeKind::Added,
        Delta::Deleted => ChangeKind::Deleted,
        Delta::Renamed => ChangeKind::Renamed,
        Delta::Copied => ChangeKind::Copied,
        Delta::Typechange => ChangeKind::TypeChange,
        Delta::Untracked => ChangeKind::Untracked,
        Delta::Conflicted => ChangeKind::Conflicted,
        _ => ChangeKind::Modified,
    }
}

pub(crate) fn convert(diff: &Diff) -> Result<Vec<FileDiff>> {
    let mut out = Vec::new();
    for i in 0..diff.deltas().len() {
        let delta = diff.get_delta(i).expect("delta index in range");
        let new_path = delta.new_file().path().map(|p| p.to_string_lossy().replace('\\', "/"));
        let old_path = delta.old_file().path().map(|p| p.to_string_lossy().replace('\\', "/"));
        let k = kind(delta.status());
        let path = match k {
            ChangeKind::Deleted => old_path.clone(),
            _ => new_path.clone(),
        }
        .unwrap_or_default();
        let old_path = if matches!(k, ChangeKind::Renamed | ChangeKind::Copied) { old_path } else { None };

        let mut fd = FileDiff { path, old_path, kind: k, binary: false, hunks: Vec::new(), truncated: false };
        let patch = Patch::from_diff(diff, i)?;
        match patch {
            None => fd.binary = true,
            Some(patch) => {
                if delta.flags().is_binary() {
                    fd.binary = true;
                } else {
                    let mut total = 0usize;
                    for h in 0..patch.num_hunks() {
                        let (hunk, nlines) = patch.hunk(h)?;
                        if total + nlines > MAX_DIFF_LINES {
                            fd.truncated = true;
                            break;
                        }
                        total += nlines;
                        let mut lines = Vec::with_capacity(nlines);
                        for l in 0..nlines {
                            let line = patch.line_in_hunk(h, l)?;
                            let lk = match line.origin() {
                                '+' => LineKind::Added,
                                '-' => LineKind::Removed,
                                ' ' => LineKind::Context,
                                _ => continue, // EOF newline markers
                            };
                            let raw = line.content();
                            let (body, no_newline) = match raw.strip_suffix(b"\n") {
                                Some(b) => (b, false),
                                None => (raw, true),
                            };
                            lines.push(DiffLine {
                                kind: lk,
                                old_lineno: line.old_lineno(),
                                new_lineno: line.new_lineno(),
                                content: String::from_utf8_lossy(body).into_owned(),
                                no_newline,
                            });
                        }
                        fd.hunks.push(Hunk {
                            header: String::from_utf8_lossy(hunk.header()).trim_end().to_string(),
                            old_start: hunk.old_start(),
                            old_lines: hunk.old_lines(),
                            new_start: hunk.new_start(),
                            new_lines: hunk.new_lines(),
                            lines,
                        });
                    }
                }
            }
        }
        out.push(fd);
    }
    Ok(out)
}

impl Repo {
    /// Working tree vs index for one file (untracked files show as all-added).
    pub fn diff_unstaged(&self, path: &str, context: u32) -> Result<Option<FileDiff>> {
        let repo = self.git2()?;
        let mut o = opts(Some(path), context);
        o.include_untracked(true).recurse_untracked_dirs(true).show_untracked_content(true);
        let diff = repo.diff_index_to_workdir(None, Some(&mut o))?;
        Ok(convert(&diff)?.into_iter().next())
    }

    /// Index vs HEAD for one file. Rename detection is on, so a staged rename
    /// can be looked up by its new path.
    pub fn diff_staged(&self, path: &str, context: u32) -> Result<Option<FileDiff>> {
        let repo = self.git2()?;
        let head_tree = match repo.head() {
            Ok(h) => Some(h.peel_to_tree()?),
            Err(_) => None,
        };
        let mut o = opts(None, context);
        let mut diff = repo.diff_tree_to_index(head_tree.as_ref(), None, Some(&mut o))?;
        diff.find_similar(None)?;
        Ok(convert(&diff)?.into_iter().find(|f| f.path == path || f.old_path.as_deref() == Some(path)))
    }

    /// All file changes introduced by a commit (vs its first parent).
    pub fn commit_diff(&self, rev: &str, context: u32) -> Result<Vec<FileDiff>> {
        let repo = self.git2()?;
        let commit = repo.revparse_single(rev)?.peel_to_commit()?;
        let tree = commit.tree()?;
        let parent_tree = match commit.parents().next() {
            Some(p) => Some(p.tree()?),
            None => None,
        };
        let mut o = opts(None, context);
        let mut diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), Some(&mut o))?;
        diff.find_similar(None)?;
        convert(&diff)
    }
}
