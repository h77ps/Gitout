//! Whole-file contents of a file at different points, for the diff and merge tools.

use git2::{ObjectType, Oid, Repository, Tree};

use crate::error::{Error, Result};
use crate::model::{ConflictVersions, DiffTarget, FileVersions, RepoState};
use crate::repo::Repo;

/// Files larger than this are not loaded into the tools.
pub const MAX_TOOL_FILE_BYTES: usize = 8 * 1024 * 1024;

/// Text of a file's bytes, or an error for binary, non-UTF-8 or huge files.
fn text(path: &str, bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_TOOL_FILE_BYTES {
        return Err(Error::other(format!("{path} is too large to show here ({} MB)", bytes.len() / (1024 * 1024))));
    }
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return Err(Error::other(format!("{path} is a binary file")));
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| Error::other(format!("{path} is not UTF-8 text")))
}

fn blob_text(repo: &Repository, id: Oid, path: &str) -> Result<String> {
    text(path, repo.find_blob(id)?.content())
}

fn tree_text(repo: &Repository, tree: &Tree, path: &str) -> Result<Option<String>> {
    match tree.get_path(std::path::Path::new(path)) {
        Ok(e) if e.kind() == Some(ObjectType::Blob) => Ok(Some(blob_text(repo, e.id(), path)?)),
        Ok(_) => Ok(None),
        Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn rev_tree<'r>(repo: &'r Repository, rev: &str) -> Result<Tree<'r>> {
    Ok(repo.revparse_single(rev)?.peel_to_tree()?)
}

/// A readable name for a commit: a branch or tag pointing at it, else its short id and subject.
fn commit_name(repo: &Repository, rev: &str) -> Option<String> {
    let commit = repo.revparse_single(rev).ok()?.peel_to_commit().ok()?;
    let id = commit.id();
    if let Ok(refs) = repo.references() {
        let mut names: Vec<(u8, String)> = refs
            .flatten()
            .filter(|r| r.resolve().ok().and_then(|r| r.target()) == Some(id) || r.target() == Some(id))
            .filter_map(|r| {
                let rank = if r.is_branch() {
                    0
                } else if r.is_remote() {
                    1
                } else if r.is_tag() {
                    2
                } else {
                    return None;
                };
                Some((rank, r.shorthand().ok()?.to_string()))
            })
            .collect();
        names.sort();
        if let Some((_, n)) = names.into_iter().next() {
            return Some(n);
        }
    }
    commit_title(repo, rev)
}

/// A commit's short id and subject.
fn commit_title(repo: &Repository, rev: &str) -> Option<String> {
    let commit = repo.revparse_single(rev).ok()?.peel_to_commit().ok()?;
    let short = commit.id().to_string()[..7].to_string();
    Some(match commit.summary().ok().flatten() {
        Some(s) => format!("{short} {s}"),
        None => short,
    })
}

impl Repo {
    /// Base, ours and theirs of a conflicted file, from index stages 1, 2 and 3.
    pub fn conflict_versions(&self, path: &str) -> Result<ConflictVersions> {
        let repo = self.git2()?;
        let index = repo.index()?;
        let conflict = index
            .conflicts()?
            .flatten()
            .find(|c| {
                [&c.ancestor, &c.our, &c.their].iter().any(|e| e.as_ref().is_some_and(|e| e.path == path.as_bytes()))
            })
            .ok_or_else(|| Error::other(format!("{path} is not conflicted")))?;
        let read = |e: &Option<git2::IndexEntry>| -> Result<Option<String>> {
            e.as_ref().map(|e| blob_text(&repo, e.id, path)).transpose()
        };
        let (base, ours, theirs) = (read(&conflict.ancestor)?, read(&conflict.our)?, read(&conflict.their)?);
        let head = || commit_name(&repo, "HEAD").unwrap_or_else(|| "HEAD".into());
        let (ours_label, theirs_label) = match self.state()? {
            RepoState::Merging => {
                (head(), commit_name(&repo, "MERGE_HEAD").unwrap_or_else(|| "the merged branch".into()))
            }
            // during a rebase git's "ours" is the branch being rebased onto, "theirs" your commit
            RepoState::Rebasing { .. } => (
                format!("{} (rebasing onto)", head()),
                format!("{} (your commit)", commit_title(&repo, "REBASE_HEAD").unwrap_or_else(|| "commit".into())),
            ),
            RepoState::CherryPicking => {
                (head(), format!("{} (cherry-picked)", commit_title(&repo, "CHERRY_PICK_HEAD").unwrap_or_default()))
            }
            RepoState::Reverting => {
                (head(), format!("revert of {}", commit_title(&repo, "REVERT_HEAD").unwrap_or_else(|| "commit".into())))
            }
            _ => ("ours".into(), "theirs".into()),
        };
        Ok(ConflictVersions { path: path.to_string(), base, ours, theirs, ours_label, theirs_label })
    }

    /// The two sides of a diff target for one file. A side is `None` where the file does not exist.
    pub fn file_versions(&self, target: &DiffTarget, path: &str) -> Result<FileVersions> {
        let repo = self.git2()?;
        let index_text = || -> Result<Option<String>> {
            let index = repo.index()?;
            index.get_path(std::path::Path::new(path), 0).map(|e| blob_text(&repo, e.id, path)).transpose()
        };
        let head_text = || -> Result<Option<String>> {
            match repo.head() {
                Ok(h) => tree_text(&repo, &h.peel_to_tree()?, path),
                Err(_) => Ok(None),
            }
        };
        let (old, new, old_label, new_label) = match target {
            DiffTarget::Unstaged => {
                let file = self.workdir().join(path);
                let new = match std::fs::read(&file) {
                    Ok(b) => Some(text(path, &b)?),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => return Err(e.into()),
                };
                (index_text()?, new, "Staged".to_string(), "Working tree".to_string())
            }
            DiffTarget::Staged => (head_text()?, index_text()?, "HEAD".into(), "Staged".into()),
            DiffTarget::Commit(rev) => {
                let commit = repo.revparse_single(rev)?.peel_to_commit()?;
                let old = match commit.parents().next() {
                    Some(p) => tree_text(&repo, &p.tree()?, path)?,
                    None => None,
                };
                let short = &commit.id().to_string()[..7];
                (old, tree_text(&repo, &commit.tree()?, path)?, format!("{short}^"), short.to_string())
            }
            DiffTarget::Range { from, to } => (
                tree_text(&repo, &rev_tree(&repo, from)?, path)?,
                tree_text(&repo, &rev_tree(&repo, to)?, path)?,
                from.clone(),
                to.clone(),
            ),
        };
        if old.is_none() && new.is_none() {
            return Err(Error::other(format!("{path} does not exist on either side")));
        }
        Ok(FileVersions { path: path.to_string(), old, new, old_label, new_label })
    }
}
