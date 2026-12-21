use std::path::{Path, PathBuf};

use crate::cli::{GitCli, Logger};
use crate::error::{Error, Result};
use crate::model::RepoSnapshot;

/// Handle to a repository working tree.
///
/// Holds paths rather than a live `git2::Repository` so it is cheap to clone and
/// always reads fresh state from disk.
#[derive(Debug, Clone)]
pub struct Repo {
    workdir: PathBuf,
    gitdir: PathBuf,
    cli: GitCli,
    helper_exe: Option<PathBuf>,
}

impl Repo {
    /// Opens the repository containing `path` (searching parent directories).
    pub fn open(path: &Path) -> Result<Repo> {
        let r = git2::Repository::discover(path)?;
        let workdir = r.workdir().ok_or_else(|| Error::other("bare repositories are not supported"))?.to_path_buf();
        let workdir = strip_trailing_sep(workdir);
        Ok(Repo { cli: GitCli::new(&workdir), gitdir: r.path().to_path_buf(), workdir, helper_exe: None })
    }

    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    pub fn gitdir(&self) -> &Path {
        &self.gitdir
    }

    pub fn cli(&self) -> &GitCli {
        &self.cli
    }

    /// Display name: the working directory's folder name.
    pub fn name(&self) -> String {
        self.workdir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.workdir.display().to_string())
    }

    pub fn set_logger(&mut self, logger: Option<Logger>) {
        self.cli.set_logger(logger);
    }

    /// Sets an environment variable for every git invocation of this repo.
    pub fn set_env(&mut self, key: &str, value: impl Into<String>) {
        self.cli.set_env(key, value);
    }

    /// Executable that implements `--sequence-editor` (see [`crate::helper`]).
    pub fn set_helper_exe(&mut self, exe: Option<PathBuf>) {
        self.helper_exe = exe;
    }

    pub fn helper_exe(&self) -> Option<&Path> {
        self.helper_exe.as_deref()
    }

    /// Opens a fresh libgit2 handle.
    pub fn git2(&self) -> Result<git2::Repository> {
        Ok(git2::Repository::open(&self.workdir)?)
    }

    /// Reads everything except history and diffs.
    pub fn snapshot(&self) -> Result<RepoSnapshot> {
        Ok(RepoSnapshot {
            workdir: self.workdir.clone(),
            head: self.head()?,
            state: self.state()?,
            status: self.status()?,
            branches: self.branches()?,
            remotes: self.remotes()?,
            tags: self.tags()?,
            stashes: self.stashes()?,
            worktrees: self.worktrees()?,
            submodules: self.submodules()?,
            group_rules: std::fs::read_to_string(self.workdir.join(crate::model::GROUP_RULES_FILE)).ok(),
        })
    }
}

fn strip_trailing_sep(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if s.len() > 1 && (s.ends_with('/') || s.ends_with('\\')) { PathBuf::from(&s[..s.len() - 1]) } else { p }
}
