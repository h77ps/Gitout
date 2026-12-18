use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::model::WorktreeInfo;
use crate::repo::Repo;

/// Parses `git worktree list --porcelain` output.
pub(crate) fn parse_worktree_porcelain(text: &str, current: &Path) -> Vec<WorktreeInfo> {
    let canon = |p: &Path| dunce_canon(p);
    let current = canon(current);
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut wt: Option<WorktreeInfo> = None;
        for line in block.lines() {
            let (key, val) = match line.split_once(' ') {
                Some((k, v)) => (k, Some(v)),
                None => (line, None),
            };
            match key {
                "worktree" => {
                    let path = PathBuf::from(val.unwrap_or_default());
                    wt = Some(WorktreeInfo {
                        is_current: canon(&path) == current,
                        path,
                        head: None,
                        branch: None,
                        is_main: out.is_empty(),
                        bare: false,
                        detached: false,
                        locked: None,
                        prunable: None,
                    });
                }
                _ => {
                    let Some(w) = wt.as_mut() else { continue };
                    match key {
                        "HEAD" => w.head = val.map(str::to_string),
                        "branch" => w.branch = val.map(|b| b.strip_prefix("refs/heads/").unwrap_or(b).to_string()),
                        "bare" => w.bare = true,
                        "detached" => w.detached = true,
                        "locked" => w.locked = Some(val.unwrap_or_default().to_string()),
                        "prunable" => w.prunable = Some(val.unwrap_or_default().to_string()),
                        _ => {}
                    }
                }
            }
        }
        if let Some(w) = wt {
            out.push(w);
        }
    }
    out
}

fn dunce_canon(p: &Path) -> PathBuf {
    let c = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    // Strip Windows verbatim prefix so paths compare equal to git's output.
    let s = c.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => c,
    }
}

impl Repo {
    pub fn worktrees(&self) -> Result<Vec<WorktreeInfo>> {
        let cli = self.cli().with_env(&[("GIT_OPTIONAL_LOCKS", "0".into())]);
        let out = cli.run(&["worktree", "list", "--porcelain"])?;
        Ok(parse_worktree_porcelain(&out.stdout, self.workdir()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain() {
        let text = "worktree /repo\nHEAD abc\nbranch refs/heads/main\n\n\
                    worktree /wt1\nHEAD def\ndetached\nlocked reason here\n\n\
                    worktree /wt2\nHEAD 123\nbranch refs/heads/x\nprunable gitdir file points to non-existent location\n\n";
        let w = parse_worktree_porcelain(text, Path::new("/wt1"));
        assert_eq!(w.len(), 3);
        assert!(w[0].is_main && !w[0].is_current);
        assert_eq!(w[0].branch.as_deref(), Some("main"));
        assert!(w[1].detached && w[1].is_current);
        assert_eq!(w[1].locked.as_deref(), Some("reason here"));
        assert!(w[2].prunable.is_some());
        assert_eq!(w[2].branch.as_deref(), Some("x"));
    }

    #[test]
    fn locked_without_reason() {
        let w = parse_worktree_porcelain("worktree /a\nHEAD x\nlocked\n", Path::new("/b"));
        assert_eq!(w[0].locked.as_deref(), Some(""));
    }
}
