//! Mutating operations, implemented with the git CLI so that hooks, config,
//! credential helpers and signing behave exactly as in a terminal.

mod rebase;
mod squash;
mod tools;

pub(crate) use tools::ToolKind;

use std::path::{Path, PathBuf};

use crate::cli::GitCli;
use crate::error::{Error, Result};
use crate::model::{ConflictSide, MergeMode, PushForce, RepoState, ResetMode, TodoItem, WorktreeKind};
use crate::repo::Repo;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    // working copy
    Stage {
        paths: Vec<String>,
    },
    StageAll,
    Unstage {
        paths: Vec<String>,
    },
    UnstageAll,
    /// Discard working-tree changes; untracked files are deleted.
    Discard {
        paths: Vec<String>,
    },
    ApplyPatch {
        patch: String,
        cached: bool,
        reverse: bool,
    },
    Commit {
        message: String,
        amend: bool,
        signoff: bool,
        allow_empty: bool,
        /// When not empty, commit only these files, with all their changes (staged or not);
        /// other staged changes stay staged. Include both paths of a staged rename.
        only: Vec<String>,
    },
    CheckoutFileAt {
        rev: String,
        path: String,
    },
    // branches
    CreateBranch {
        name: String,
        start: Option<String>,
        checkout: bool,
    },
    /// Switch to a local branch, or detach at any other revision.
    Checkout {
        target: String,
    },
    CheckoutRemote {
        remote_branch: String,
        local_name: String,
    },
    StashAndCheckout {
        target: String,
    },
    RenameBranch {
        old: String,
        new: String,
    },
    /// Delete several local branches in one `git branch -d`; without `force` git still deletes
    /// the merged ones and reports the rest.
    DeleteBranches {
        names: Vec<String>,
        force: bool,
    },
    DeleteBranch {
        name: String,
        force: bool,
    },
    SetUpstream {
        branch: String,
        upstream: Option<String>,
    },
    // merge / rebase / history editing
    Merge {
        target: String,
        mode: MergeMode,
    },
    Rebase {
        onto: String,
        autostash: bool,
    },
    InteractiveRebase {
        base: Option<String>,
        todo: Vec<TodoItem>,
        autostash: bool,
    },
    /// Continue the in-progress merge, rebase, cherry-pick or revert.
    Continue,
    Abort,
    Skip,
    ResolveConflict {
        path: String,
        side: ConflictSide,
    },
    MarkResolved {
        paths: Vec<String>,
    },
    /// Write a merge tool's result to the working file, and `git add` it when `mark_resolved`.
    SaveMergeResult {
        path: String,
        content: String,
        mark_resolved: bool,
    },
    MergeTool {
        path: String,
        /// Tool name; `None` uses git's `merge.tool`.
        tool: Option<String>,
    },
    Reset {
        target: String,
        mode: ResetMode,
    },
    Revert {
        commit: String,
    },
    CherryPick {
        commits: Vec<String>,
    },
    /// Squash a run of commits on the current branch into one with `message` (see
    /// `Repo::squash_check` for which runs are allowed).
    Squash {
        commits: Vec<String>,
        message: String,
    },
    /// Undo the newest commit, `commit`, keeping its changes staged (`git reset --soft` to its
    /// parent; see `Repo::uncommit_check`).
    Uncommit {
        commit: String,
    },
    /// Reverse a journal entry (see `crate::undo`).
    Undo {
        entry: Box<crate::undo::UndoEntry>,
    },
    // stash
    StashPush {
        message: Option<String>,
        include_untracked: bool,
        keep_index: bool,
    },
    StashApply {
        index: usize,
    },
    StashPop {
        index: usize,
    },
    StashDrop {
        index: usize,
    },
    // tags
    CreateTag {
        name: String,
        target: String,
        message: Option<String>,
    },
    DeleteTag {
        name: String,
    },
    PushTag {
        remote: String,
        name: String,
    },
    // remotes
    Fetch {
        remote: Option<String>,
        prune: bool,
    },
    Pull {
        rebase: bool,
    },
    Push {
        remote: String,
        branch: String,
        set_upstream: bool,
        force: PushForce,
    },
    DeleteRemoteBranch {
        remote: String,
        branch: String,
    },
    AddRemote {
        name: String,
        url: String,
    },
    RemoveRemote {
        name: String,
    },
    RenameRemote {
        old: String,
        new: String,
    },
    // worktrees
    AddWorktree {
        path: PathBuf,
        kind: WorktreeKind,
    },
    RemoveWorktree {
        path: PathBuf,
        force: bool,
    },
    LockWorktree {
        path: PathBuf,
        reason: Option<String>,
    },
    UnlockWorktree {
        path: PathBuf,
    },
    PruneWorktrees,
    // submodules
    /// `git submodule update --init --recursive`, for all submodules when `paths` is empty.
    UpdateSubmodules {
        paths: Vec<String>,
        /// `--remote`: the newest commit of each submodule's remote branch instead of the one the
        /// project records (commit the project afterwards to record it).
        latest: bool,
    },
    AddSubmodule {
        url: String,
        path: String,
    },
    /// Deinitialises the submodule and stages its removal (`git rm`).
    RemoveSubmodule {
        path: String,
    },
}

fn short(id: &str) -> &str {
    if id.len() == 40 && id.chars().all(|c| c.is_ascii_hexdigit()) { &id[..7] } else { id }
}

impl Op {
    /// Short human-readable description, for progress and toasts.
    pub fn label(&self) -> String {
        use Op::*;
        match self {
            Stage { paths } => format!("Stage {}", count(paths)),
            StageAll => "Stage all".into(),
            Unstage { paths } => format!("Unstage {}", count(paths)),
            UnstageAll => "Unstage all".into(),
            Discard { paths } => format!("Discard {}", count(paths)),
            ApplyPatch { cached: true, reverse: false, .. } => "Stage selection".into(),
            ApplyPatch { cached: true, reverse: true, .. } => "Unstage selection".into(),
            ApplyPatch { .. } => "Discard selection".into(),
            Commit { amend: true, only, .. } if !only.is_empty() => format!("Amend commit with {}", count(only)),
            Commit { amend: true, .. } => "Amend commit".into(),
            Commit { only, .. } if !only.is_empty() => format!("Commit {}", count(only)),
            Commit { .. } => "Commit".into(),
            CheckoutFileAt { rev, path } => format!("Checkout {path} at {}", short(rev)),
            CreateBranch { name, .. } => format!("Create branch {name}"),
            Checkout { target } => format!("Checkout {}", short(target)),
            CheckoutRemote { remote_branch, .. } => format!("Checkout {remote_branch}"),
            StashAndCheckout { target } => format!("Stash and checkout {}", short(target)),
            RenameBranch { old, new } => format!("Rename {old} to {new}"),
            DeleteBranch { name, .. } => format!("Delete branch {name}"),
            DeleteBranches { names, .. } => format!("Delete {} branches", names.len()),
            SetUpstream { branch, upstream: Some(u) } => format!("Set upstream of {branch} to {u}"),
            SetUpstream { branch, upstream: None } => format!("Unset upstream of {branch}"),
            Merge { target, .. } => format!("Merge {}", short(target)),
            Rebase { onto, .. } => format!("Rebase onto {}", short(onto)),
            InteractiveRebase { .. } => "Interactive rebase".into(),
            Continue => "Continue".into(),
            Abort => "Abort".into(),
            Skip => "Skip".into(),
            ResolveConflict { path, side } => format!("Resolve {path} using {side:?}"),
            MarkResolved { paths } => format!("Mark {} resolved", count(paths)),
            SaveMergeResult { path, mark_resolved: true, .. } => format!("Resolve {path}"),
            SaveMergeResult { path, .. } => format!("Save {path}"),
            MergeTool { path, .. } => format!("Merge tool for {path}"),
            Reset { target, mode } => format!("Reset ({mode:?}) to {}", short(target)),
            Revert { commit } => format!("Revert {}", short(commit)),
            CherryPick { commits } => match commits.as_slice() {
                [one] => format!("Cherry-pick {}", short(one)),
                many => format!("Cherry-pick {} commits", many.len()),
            },
            Squash { commits, .. } => format!("Squash {} commits", commits.len()),
            Uncommit { commit } => format!("Uncommit {}", short(commit)),
            Undo { entry } => format!("{} {}", if entry.redo { "Redo" } else { "Undo" }, entry.label),
            StashPush { .. } => "Stash changes".into(),
            StashApply { index } => format!("Apply stash@{{{index}}}"),
            StashPop { index } => format!("Pop stash@{{{index}}}"),
            StashDrop { index } => format!("Drop stash@{{{index}}}"),
            CreateTag { name, .. } => format!("Create tag {name}"),
            DeleteTag { name } => format!("Delete tag {name}"),
            PushTag { name, remote } => format!("Push tag {name} to {remote}"),
            Fetch { remote: Some(r), .. } => format!("Fetch {r}"),
            Fetch { remote: None, .. } => "Fetch all".into(),
            Pull { rebase: true } => "Pull (rebase)".into(),
            Pull { rebase: false } => "Pull (merge)".into(),
            Push { remote, branch, .. } => format!("Push {branch} to {remote}"),
            DeleteRemoteBranch { remote, branch } => format!("Delete {remote}/{branch}"),
            AddRemote { name, .. } => format!("Add remote {name}"),
            RemoveRemote { name } => format!("Remove remote {name}"),
            RenameRemote { old, new } => format!("Rename remote {old} to {new}"),
            AddWorktree { path, .. } => format!("Add worktree {}", path.display()),
            RemoveWorktree { path, .. } => format!("Remove worktree {}", path.display()),
            LockWorktree { path, .. } => format!("Lock worktree {}", path.display()),
            UnlockWorktree { path } => format!("Unlock worktree {}", path.display()),
            PruneWorktrees => "Prune worktrees".into(),
            UpdateSubmodules { paths, latest } => {
                let what =
                    if paths.is_empty() { "submodules".to_string() } else { format!("submodule {}", count(paths)) };
                format!("Update {what}{}", if *latest { " to latest" } else { "" })
            }
            AddSubmodule { path, .. } => format!("Add submodule {path}"),
            RemoveSubmodule { path } => format!("Remove submodule {path}"),
        }
    }

    /// Operations that talk to remotes and may take a while.
    pub fn is_network(&self) -> bool {
        matches!(
            self,
            Op::Fetch { .. }
                | Op::Pull { .. }
                | Op::Push { .. }
                | Op::PushTag { .. }
                | Op::DeleteRemoteBranch { .. }
                | Op::UpdateSubmodules { .. }
                | Op::AddSubmodule { .. }
        )
    }
}

impl Repo {
    /// `path` as a file in the working tree, refusing anything that would leave it.
    fn inside(&self, path: &str) -> Result<PathBuf> {
        let file = self.workdir().join(path);
        let escapes = Path::new(path).is_absolute() || path.split(['/', '\\']).any(|c| c == "..");
        if path.trim().is_empty() || escapes || !file.starts_with(self.workdir()) {
            return Err(Error::other(format!("{path} is outside the repository")));
        }
        Ok(file)
    }
}

fn count(paths: &[String]) -> String {
    match paths {
        [one] => one.clone(),
        many => format!("{} files", many.len()),
    }
}

fn args_with_paths<'a>(base: &[&'a str], paths: &'a [String]) -> Vec<&'a str> {
    let mut v = base.to_vec();
    v.push("--");
    v.extend(paths.iter().map(String::as_str));
    v
}

/// Splits `remote/branch` using the longest matching remote name.
fn split_remote<'a>(name: &'a str, remotes: &[String]) -> Option<(&'a str, &'a str)> {
    remotes
        .iter()
        .filter(|r| name.len() > r.len() + 1 && name.starts_with(r.as_str()) && name.as_bytes()[r.len()] == b'/')
        .max_by_key(|r| r.len())
        .map(|r| (&name[..r.len()], &name[r.len() + 1..]))
}

fn p(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

impl Repo {
    /// Adds a worktree for an existing branch. `input` may be a local branch, `remote/branch`, or a
    /// branch that exists only on a remote; remote branches are fetched if needed and checked out
    /// as a local branch that tracks them.
    fn add_worktree_for_branch(&self, cli: &GitCli, path: &str, input: &str) -> Result<String> {
        let name = input.trim();
        let name = name.strip_prefix("refs/heads/").or_else(|| name.strip_prefix("refs/remotes/")).unwrap_or(name);
        if name.is_empty() {
            return Err(Error::other("branch is required"));
        }
        let repo = self.git2()?;
        let has = |r: &str| repo.find_reference(r).is_ok();
        let run = |args: &[&str]| cli.run(args).map(|o| o.text());
        if has(&format!("refs/heads/{name}")) {
            return run(&["worktree", "add", path, name]);
        }
        let remotes: Vec<String> = repo.remotes()?.iter().flatten().flatten().map(str::to_string).collect();
        let (remote, branch) = match split_remote(name, &remotes) {
            Some((r, b)) => (r.to_string(), b),
            None => {
                let found: Vec<&String> = remotes.iter().filter(|r| has(&format!("refs/remotes/{r}/{name}"))).collect();
                match found.as_slice() {
                    [r] => ((*r).clone(), name),
                    [] => {
                        // not fetched yet: try origin first, then the other remotes
                        let mut order: Vec<&String> = remotes.iter().filter(|r| *r == "origin").collect();
                        order.extend(remotes.iter().filter(|r| *r != "origin"));
                        let r = order
                            .into_iter()
                            .find(|r| run(&["fetch", r, name]).is_ok() && has(&format!("refs/remotes/{r}/{name}")))
                            .ok_or_else(|| {
                                Error::other(format!("branch {name} was not found locally or on any remote"))
                            })?;
                        (r.clone(), name)
                    }
                    many => {
                        let names: Vec<String> = many.iter().map(|r| format!("{r}/{name}")).collect();
                        return Err(Error::other(format!(
                            "{name} exists on several remotes; choose one of {}",
                            names.join(", ")
                        )));
                    }
                }
            }
        };
        if has(&format!("refs/heads/{branch}")) {
            return run(&["worktree", "add", path, branch]);
        }
        let tracking = format!("{remote}/{branch}");
        if !has(&format!("refs/remotes/{tracking}")) {
            run(&["fetch", &remote, branch])?;
            if !has(&format!("refs/remotes/{tracking}")) {
                return Err(Error::other(format!("{tracking} was not found after fetching")));
            }
        }
        run(&["worktree", "add", "--track", "-b", branch, path, &tracking])
    }

    /// Whether `path` is in the working tree or the index.
    fn known_path(&self, path: &str) -> bool {
        if self.workdir().join(path).symlink_metadata().is_ok() {
            return true;
        }
        self.git2().and_then(|r| Ok(r.index()?)).is_ok_and(|i| i.get_path(Path::new(path), 0).is_some())
    }

    pub fn execute(&self, op: &Op) -> Result<String> {
        self.execute_with_progress(op, &mut |_| {})
    }

    /// Runs an operation, streaming progress lines for network operations.
    /// Returns git's combined output.
    pub fn execute_with_progress(&self, op: &Op, progress: &mut dyn FnMut(&str)) -> Result<String> {
        let cli = self.cli();
        let run = |args: &[&str]| cli.run(args).map(|o| o.text());
        let stream =
            |args: &[&str], progress: &mut dyn FnMut(&str)| cli.run_streaming(args, progress).map(|o| o.text());

        use Op::*;
        match op {
            Stage { paths } => run(&args_with_paths(&["add", "-A"], paths)),
            StageAll => run(&["add", "-A"]),
            Unstage { paths } => {
                if self.head()?.unborn {
                    run(&args_with_paths(&["rm", "--cached", "-r", "-q"], paths))
                } else {
                    run(&args_with_paths(&["restore", "--staged"], paths))
                }
            }
            UnstageAll => {
                if self.head()?.unborn {
                    run(&["rm", "--cached", "-r", "-q", "."])
                } else {
                    run(&["reset", "-q"])
                }
            }
            Discard { paths } => self.discard(paths),
            ApplyPatch { patch, cached, reverse } => {
                let mut args = vec!["apply", "--whitespace=nowarn"];
                if *cached {
                    args.push("--cached");
                }
                if *reverse {
                    args.push("--reverse");
                }
                args.push("-");
                cli.run_with_stdin(&args, patch.as_bytes()).map(|o| o.text())
            }
            Commit { message, amend, signoff, allow_empty, only } => {
                if !only.is_empty() {
                    // `add` refuses a path that is in neither the index nor the working tree
                    // (the old path of a staged rename), but `commit -- <paths>` needs it
                    let add: Vec<String> = only.iter().filter(|p| self.known_path(p)).cloned().collect();
                    if !add.is_empty() {
                        run(&args_with_paths(&["add", "-A"], &add))?;
                    }
                }
                let mut args = vec!["commit", "-F", "-"];
                if *amend {
                    args.push("--amend");
                }
                if *signoff {
                    args.push("--signoff");
                }
                if *allow_empty {
                    args.push("--allow-empty");
                }
                if !only.is_empty() {
                    args.push("--");
                    args.extend(only.iter().map(String::as_str));
                }
                cli.run_with_stdin(&args, message.as_bytes()).map(|o| o.text())
            }
            CheckoutFileAt { rev, path } => run(&["checkout", rev, "--", path]),
            CreateBranch { name, start, checkout } => {
                let mut args = if *checkout { vec!["switch", "-c", name] } else { vec!["branch", name] };
                if let Some(s) = start {
                    args.push(s);
                }
                run(&args)
            }
            Checkout { target } => self.checkout(cli, target),
            CheckoutRemote { remote_branch, local_name } => {
                run(&["switch", "-c", local_name, "--track", remote_branch])
            }
            StashAndCheckout { target } => {
                let msg = format!("gitout: auto-stash before checkout of {}", short(target));
                let mut out = run(&["stash", "push", "-m", &msg])?;
                out.push('\n');
                out.push_str(&self.checkout(cli, target)?);
                Ok(out)
            }
            RenameBranch { old, new } => run(&["branch", "-m", old, new]),
            DeleteBranch { name, force } => run(&["branch", if *force { "-D" } else { "-d" }, name]),
            DeleteBranches { names, force } => {
                let mut args = vec!["branch", if *force { "-D" } else { "-d" }, "--"];
                args.extend(names.iter().map(String::as_str));
                run(&args)
            }
            SetUpstream { branch, upstream: Some(u) } => run(&["branch", &format!("--set-upstream-to={u}"), branch]),
            SetUpstream { branch, upstream: None } => run(&["branch", "--unset-upstream", branch]),
            Merge { target, mode } => {
                let mut args = vec!["merge", "--no-edit"];
                match mode {
                    MergeMode::Default => {}
                    MergeMode::NoFastForward => args.push("--no-ff"),
                    MergeMode::FastForwardOnly => args.push("--ff-only"),
                    MergeMode::Squash => args.push("--squash"),
                }
                args.push(target);
                run(&args)
            }
            Rebase { onto, autostash } => {
                run(&["rebase", if *autostash { "--autostash" } else { "--no-autostash" }, onto])
            }
            InteractiveRebase { base, todo, autostash } => self.interactive_rebase(base.as_deref(), todo, *autostash),
            Continue => match self.state()? {
                RepoState::Merging => run(&["commit", "--no-edit"]),
                RepoState::Rebasing { .. } => run(&["rebase", "--continue"]),
                RepoState::CherryPicking => run(&["cherry-pick", "--continue"]),
                RepoState::Reverting => run(&["revert", "--continue"]),
                RepoState::ApplyMailbox => run(&["am", "--continue"]),
                _ => Err(Error::other("no operation in progress")),
            },
            Abort => match self.state()? {
                RepoState::Merging => run(&["merge", "--abort"]),
                RepoState::Rebasing { .. } => run(&["rebase", "--abort"]),
                RepoState::CherryPicking => run(&["cherry-pick", "--abort"]),
                RepoState::Reverting => run(&["revert", "--abort"]),
                RepoState::ApplyMailbox => run(&["am", "--abort"]),
                RepoState::Bisecting => run(&["bisect", "reset"]),
                RepoState::Clean => Err(Error::other("no operation in progress")),
            },
            Skip => match self.state()? {
                RepoState::Rebasing { .. } => run(&["rebase", "--skip"]),
                RepoState::CherryPicking => run(&["cherry-pick", "--skip"]),
                RepoState::Reverting => run(&["revert", "--skip"]),
                RepoState::ApplyMailbox => run(&["am", "--skip"]),
                _ => Err(Error::other("nothing to skip")),
            },
            ResolveConflict { path, side } => self.resolve_conflict(cli, path, *side),
            MarkResolved { paths } => run(&args_with_paths(&["add", "-A"], paths)),
            SaveMergeResult { path, content, mark_resolved } => {
                let file = self.inside(path)?;
                std::fs::write(&file, content)?;
                if *mark_resolved { run(&["add", "--", path]) } else { Ok(String::new()) }
            }
            MergeTool { path, tool } => {
                let tool = self.resolve_tool(ToolKind::Merge, tool.as_deref())?;
                run(&["mergetool", "--no-prompt", &format!("--tool={tool}"), "--", path])
            }
            Reset { target, mode } => {
                let m = match mode {
                    ResetMode::Soft => "--soft",
                    ResetMode::Mixed => "--mixed",
                    ResetMode::Hard => "--hard",
                };
                run(&["reset", "-q", m, target])
            }
            Revert { commit } => {
                if self.commit_info(commit)?.parents.len() > 1 {
                    run(&["revert", "--no-edit", "-m", "1", commit])
                } else {
                    run(&["revert", "--no-edit", commit])
                }
            }
            Squash { commits, message } => self.squash(commits, message),
            Undo { entry } => self.undo(entry),
            Uncommit { commit } => {
                let plan = self.uncommit_check(commit).map_err(Error::other)?;
                run(&["reset", "--soft", &plan.parent])
            }
            CherryPick { commits } => {
                let mut args = vec!["cherry-pick"];
                let mut any_merge = false;
                for c in commits {
                    any_merge |= self.commit_info(c)?.parents.len() > 1;
                }
                if any_merge {
                    args.extend(["-m", "1"]);
                }
                args.extend(commits.iter().map(String::as_str));
                run(&args)
            }
            StashPush { message, include_untracked, keep_index } => {
                let mut args = vec!["stash", "push"];
                if *include_untracked {
                    args.push("--include-untracked");
                }
                if *keep_index {
                    args.push("--keep-index");
                }
                if let Some(m) = message.as_deref().filter(|m| !m.trim().is_empty()) {
                    args.extend(["-m", m]);
                }
                run(&args)
            }
            StashApply { index } => run(&["stash", "apply", &format!("stash@{{{index}}}")]),
            StashPop { index } => run(&["stash", "pop", &format!("stash@{{{index}}}")]),
            StashDrop { index } => run(&["stash", "drop", &format!("stash@{{{index}}}")]),
            CreateTag { name, target, message } => match message.as_deref().filter(|m| !m.trim().is_empty()) {
                Some(m) => run(&["tag", "-a", name, "-m", m, target]),
                None => run(&["tag", name, target]),
            },
            DeleteTag { name } => run(&["tag", "-d", name]),
            PushTag { remote, name } => stream(&["push", "--progress", remote, &format!("refs/tags/{name}")], progress),
            Fetch { remote, prune } => {
                let mut args = vec!["fetch", "--progress"];
                if *prune {
                    args.push("--prune");
                }
                match remote {
                    Some(r) => args.push(r),
                    None => args.push("--all"),
                }
                stream(&args, progress)
            }
            Pull { rebase } => {
                stream(&["pull", "--progress", if *rebase { "--rebase" } else { "--no-rebase" }], progress)
            }
            Push { remote, branch, set_upstream, force } => {
                let mut args = vec!["push", "--progress"];
                if *set_upstream {
                    args.push("--set-upstream");
                }
                match force {
                    PushForce::No => {}
                    PushForce::WithLease => args.push("--force-with-lease"),
                    PushForce::Force => args.push("--force"),
                }
                args.push(remote);
                args.push(branch);
                stream(&args, progress)
            }
            DeleteRemoteBranch { remote, branch } => {
                stream(&["push", "--progress", remote, "--delete", branch], progress)
            }
            AddRemote { name, url } => run(&["remote", "add", name, url]),
            RemoveRemote { name } => run(&["remote", "remove", name]),
            RenameRemote { old, new } => run(&["remote", "rename", old, new]),
            AddWorktree { path, kind } => {
                let path = p(path);
                match kind {
                    WorktreeKind::NewBranch { name, start } => {
                        let mut args = vec!["worktree", "add", "-b", name, &path];
                        if let Some(s) = start {
                            args.push(s);
                        }
                        run(&args)
                    }
                    WorktreeKind::Existing { branch } => self.add_worktree_for_branch(cli, &path, branch),
                    WorktreeKind::Detached { commit } => run(&["worktree", "add", "--detach", &path, commit]),
                }
            }
            UpdateSubmodules { paths, latest } => {
                let mut base = vec!["submodule", "update", "--init", "--recursive", "--progress"];
                if *latest {
                    base.push("--remote");
                }
                stream(&args_with_paths(&base, paths), progress)
            }
            AddSubmodule { url, path } => {
                self.inside(path)?;
                let path = path.trim_end_matches(['/', '\\']);
                let mut out = stream(&["submodule", "add", "--progress", "--", url.trim(), path], progress)?;
                // its own submodules, if any
                out += &stream(&["submodule", "update", "--init", "--recursive", "--progress", "--", path], progress)?;
                Ok(out)
            }
            RemoveSubmodule { path } => {
                self.inside(path)?;
                let mut out = run(&["submodule", "deinit", "--force", "--", path])?;
                out += &run(&["rm", "--force", "--", path])?;
                Ok(out)
            }
            RemoveWorktree { path, force } => {
                let path = p(path);
                if *force {
                    run(&["worktree", "remove", "--force", &path])
                } else {
                    run(&["worktree", "remove", &path])
                }
            }
            LockWorktree { path, reason } => {
                let path = p(path);
                match reason.as_deref().filter(|r| !r.is_empty()) {
                    Some(r) => run(&["worktree", "lock", "--reason", r, &path]),
                    None => run(&["worktree", "lock", &path]),
                }
            }
            UnlockWorktree { path } => run(&["worktree", "unlock", &p(path)]),
            PruneWorktrees => run(&["worktree", "prune", "-v"]),
        }
    }

    fn checkout(&self, cli: &GitCli, target: &str) -> Result<String> {
        let repo = self.git2()?;
        let is_branch = repo.find_branch(target, git2::BranchType::Local).is_ok();
        let out = if is_branch { cli.run(&["switch", target])? } else { cli.run(&["switch", "--detach", target])? };
        Ok(out.text())
    }

    fn discard(&self, paths: &[String]) -> Result<String> {
        let status = self.status()?;
        let untracked: Vec<String> = paths
            .iter()
            .filter(|p| status.unstaged.iter().any(|e| &e.path == *p && e.kind == crate::model::ChangeKind::Untracked))
            .cloned()
            .collect();
        let tracked: Vec<String> = paths.iter().filter(|p| !untracked.contains(p)).cloned().collect();
        let mut out = String::new();
        if !untracked.is_empty() {
            out += &self.cli().run(&args_with_paths(&["clean", "-f", "-d", "-q"], &untracked))?.text();
        }
        if !tracked.is_empty() {
            out += &self.cli().run(&args_with_paths(&["restore", "--worktree"], &tracked))?.text();
        }
        Ok(out)
    }

    fn resolve_conflict(&self, cli: &GitCli, path: &str, side: ConflictSide) -> Result<String> {
        let entry = self
            .status()?
            .conflicted
            .into_iter()
            .find(|c| c.path == path)
            .ok_or_else(|| Error::other(format!("{path} is not conflicted")))?;
        let exists = match side {
            ConflictSide::Ours => entry.ours,
            ConflictSide::Theirs => entry.theirs,
        };
        if exists {
            let flag = if side == ConflictSide::Ours { "--ours" } else { "--theirs" };
            cli.run(&["checkout", flag, "--", path])?;
            Ok(cli.run(&["add", "--", path])?.text())
        } else {
            Ok(cli.run(&["rm", "-q", "--", path])?.text())
        }
    }
}

/// Clones `url` into `dest`, streaming progress.
pub fn clone(url: &str, dest: &Path, progress: &mut dyn FnMut(&str)) -> Result<Repo> {
    let parent = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let cli = GitCli::new(parent);
    cli.run_streaming(&["clone", "--progress", url, &p(dest)], progress)?;
    Repo::open(dest)
}

/// Creates a new repository at `path` (creating the directory).
pub fn init(path: &Path) -> Result<Repo> {
    std::fs::create_dir_all(path)?;
    GitCli::new(path).run(&["init", "-q"])?;
    Repo::open(path)
}
