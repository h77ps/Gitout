#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use gitout_core::{Op, Repo};
use tempfile::TempDir;

/// Run a raw git command in `dir`, asserting success, returning trimmed stdout.
pub fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_EDITOR", ":")
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub fn configure(dir: &Path) {
    git_in(dir, &["config", "user.name", "Test User"]);
    git_in(dir, &["config", "user.email", "test@example.com"]);
    git_in(dir, &["config", "commit.gpgsign", "false"]);
    git_in(dir, &["config", "tag.gpgsign", "false"]);
    git_in(dir, &["config", "core.autocrlf", "false"]);
}

pub struct TestRepo {
    pub dir: TempDir,
    pub repo: Repo,
}

impl TestRepo {
    /// Empty repository on branch `main` (unborn HEAD).
    pub fn empty() -> Self {
        let dir = TempDir::new().unwrap();
        git_in(dir.path(), &["init", "-q", "-b", "main"]);
        configure(dir.path());
        let mut repo = Repo::open(dir.path()).unwrap();
        repo.set_helper_exe(Some(PathBuf::from(env!("CARGO_BIN_EXE_gitout-helper"))));
        // like `git_in`: the machine's system config stays out of ops too (Git for Windows sets
        // core.autocrlf=true there, which checks submodules out with CRLF)
        repo.set_env("GIT_CONFIG_NOSYSTEM", "1");
        TestRepo { dir, repo }
    }

    /// Repository with one initial commit containing `README.md`.
    pub fn new() -> Self {
        let t = Self::empty();
        t.commit_file("README.md", "hello\n", "initial");
        t
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn write(&self, rel: &str, content: &str) {
        let p = self.path().join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(p, content).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.path().join(rel)).unwrap()
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.path().join(rel).exists()
    }

    pub fn git(&self, args: &[&str]) -> String {
        git_in(self.path(), args)
    }

    /// Write, stage and commit a file with raw git; returns the new commit id.
    pub fn commit_file(&self, rel: &str, content: &str, msg: &str) -> String {
        self.write(rel, content);
        self.git(&["add", "--", rel]);
        self.git(&["commit", "-q", "-m", msg]);
        self.head()
    }

    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    pub fn branch(&self) -> String {
        self.git(&["rev-parse", "--abbrev-ref", "HEAD"])
    }

    /// Content of `rel` in the index.
    pub fn index_content(&self, rel: &str) -> String {
        self.git(&["show", &format!(":{rel}")])
    }

    pub fn run(&self, op: Op) -> String {
        match self.repo.execute(&op) {
            Ok(s) => s,
            Err(e) => panic!("op {} failed: {e}", op.label()),
        }
    }

    pub fn run_err(&self, op: Op) -> String {
        match self.repo.execute(&op) {
            Ok(_) => panic!("op {} unexpectedly succeeded", op.label()),
            Err(e) => e.to_string(),
        }
    }

    pub fn log_subjects(&self) -> Vec<String> {
        self.git(&["log", "--format=%s"]).lines().map(str::to_string).collect()
    }
}

/// A bare repository usable as a remote.
pub fn bare_remote() -> TempDir {
    let dir = TempDir::new().unwrap();
    git_in(dir.path(), &["init", "-q", "--bare", "-b", "main"]);
    dir
}

pub fn s(v: &str) -> String {
    v.to_string()
}
