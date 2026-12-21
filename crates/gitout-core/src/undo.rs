//! Undo and redo: a journal of what ops changed, and reversing the newest one.
//!
//! Before an op runs, [`UndoJournal::run`] records HEAD, the local branches and tags, their upstream
//! config, the stash list and the index (and, for ops that throw work away, a snapshot of every
//! file); afterwards it records them again. Undo puts back what differs, after
//! [`Repo::undo_check`] has made sure nothing moved since (so later work, including work done in a
//! terminal, is never thrown away). An op that stops on a conflict stays pending until it is
//! finished (one entry, under its own name) or aborted (none). A successful undo records its own
//! reverse as a redo entry, and redoing records the reverse back.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use git2::{BranchType, Oid};

use crate::cli::GitCli;
use crate::error::{Error, Result};
use crate::model::{MergeMode, RepoState, ResetMode};
use crate::ops::Op;
use crate::repo::Repo;

/// How many entries the journal keeps.
pub const MAX_UNDO: usize = 50;

/// A branch's upstream config: `branch.<name>.remote` and `.merge`.
pub type Upstream = (Option<String>, Option<String>);

/// What undo compares and puts back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefState {
    /// Full name of the checked-out branch (`refs/heads/main`); `None` when HEAD is detached.
    pub branch: Option<String>,
    /// The commit HEAD points at; `None` on an unborn branch.
    pub head: Option<String>,
    /// `refs/heads/*` and `refs/tags/*`, full name to target.
    pub refs: BTreeMap<String, String>,
    /// Upstream config by short branch name.
    pub upstreams: BTreeMap<String, Upstream>,
    /// Stash entries, newest first: commit and reflog message.
    pub stash: Vec<(String, String)>,
    /// Tree of the index; `None` while it has conflicts.
    pub index: Option<String>,
    /// Tree of every file in the working copy that is not ignored (untracked ones included);
    /// only recorded for [`UndoMode::Files`].
    pub files: Option<String>,
}

impl RefState {
    /// Same branches, tags, HEAD, upstreams and stash (not the index or files).
    fn same_refs(&self, other: &RefState) -> bool {
        self.branch == other.branch
            && self.head == other.head
            && self.refs == other.refs
            && self.upstreams == other.upstreams
            && self.stash == other.stash
    }
}

/// How undo moves things back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoMode {
    /// The op left the files alone (commit, amend, uncommit, reset --soft): `reset --soft`.
    Soft,
    /// The op reset the index (reset --mixed): `reset --soft`, then the index as it was.
    Mixed,
    /// The files followed the branch (merge, rebase, pull, checkout…): `reset --keep` or
    /// `checkout`, which refuse rather than overwrite local changes.
    Keep,
    /// The op threw work away (discard, reset --hard, stash…): the index and every file go back to
    /// the snapshot taken before it.
    Files,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoEntry {
    pub id: u64,
    /// The op's label, e.g. "Merge feature".
    pub label: String,
    pub mode: UndoMode,
    pub before: RefState,
    pub after: RefState,
    /// A redo entry: it reverses an undo.
    pub redo: bool,
}

impl UndoEntry {
    /// Refs whose target the op changed, created or deleted.
    fn changed_refs(&self) -> Vec<&String> {
        let names: BTreeSet<&String> = self.before.refs.keys().chain(self.after.refs.keys()).collect();
        names.into_iter().filter(|r| self.before.refs.get(*r) != self.after.refs.get(*r)).collect()
    }
}

/// What undoing an entry will do, for the confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoPlan {
    pub label: String,
    /// One line per change, e.g. "main: back to abc1234".
    pub changes: Vec<String>,
    /// Remote branches that already have commits the undo takes off a branch: pushing that
    /// branch afterwards needs force.
    pub pushed_to: Vec<String>,
    /// The undo changes files in the working copy (or the index), not just refs.
    pub touches_files: bool,
}

/// An op that has started and is not finished yet (stopped on a conflict).
#[derive(Debug, Clone)]
struct Started {
    label: String,
    mode: UndoMode,
    before: RefState,
}

/// The undo and redo entries of one repository, newest last. Kept in memory only.
#[derive(Debug, Default)]
pub struct UndoJournal {
    entries: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
    pending: Option<Started>,
    next_id: u64,
}

/// How undo reverses `op`, or `None` when the journal does not record it.
pub fn undo_mode(op: &Op) -> Option<UndoMode> {
    match op {
        // committing only some files also stages them first: undo puts the index back as it was
        Op::Commit { only, .. } if !only.is_empty() => Some(UndoMode::Mixed),
        Op::Commit { .. } | Op::Uncommit { .. } => Some(UndoMode::Soft),
        Op::Reset { mode: ResetMode::Soft, .. } => Some(UndoMode::Soft),
        Op::Reset { mode: ResetMode::Mixed, .. } => Some(UndoMode::Mixed),
        Op::Merge { mode: MergeMode::Squash, .. }
        | Op::Reset { mode: ResetMode::Hard, .. }
        | Op::Discard { .. }
        | Op::ApplyPatch { cached: false, .. }
        | Op::CheckoutFileAt { .. }
        | Op::StashPush { .. }
        | Op::StashApply { .. }
        | Op::StashPop { .. }
        | Op::StashAndCheckout { .. } => Some(UndoMode::Files),
        Op::Merge { .. }
        | Op::Rebase { .. }
        | Op::InteractiveRebase { .. }
        | Op::CherryPick { .. }
        | Op::Revert { .. }
        | Op::Squash { .. }
        | Op::Pull { .. }
        | Op::CreateBranch { .. }
        | Op::Checkout { .. }
        | Op::CheckoutRemote { .. }
        | Op::RenameBranch { .. }
        | Op::DeleteBranch { .. }
        | Op::DeleteBranches { .. }
        | Op::SetUpstream { .. }
        | Op::CreateTag { .. }
        | Op::DeleteTag { .. }
        | Op::StashDrop { .. } => Some(UndoMode::Keep),
        _ => None,
    }
}

impl UndoJournal {
    /// The entry undo would reverse next.
    pub fn top(&self) -> Option<&UndoEntry> {
        self.entries.last()
    }

    /// The entry redo would apply next.
    pub fn redo_top(&self) -> Option<&UndoEntry> {
        self.redo.last()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Undo entries, newest first.
    pub fn entries(&self) -> impl Iterator<Item = &UndoEntry> {
        self.entries.iter().rev()
    }

    /// Runs `op`, recording it when it changes what undo can put back. `Op::Undo` moves its entry
    /// to the other list, reversed.
    pub fn run(&mut self, repo: &Repo, op: &Op, progress: &mut dyn FnMut(&str)) -> Result<String> {
        if let Op::Undo { entry } = op {
            return self.run_undo(repo, entry, progress);
        }
        let busy_before = repo.state().map(|s| s != RepoState::Clean).unwrap_or(false);
        if !busy_before {
            // finished or aborted outside Gitout
            self.pending = None;
        }
        let start = match undo_mode(op) {
            // committing a merge, or other steps of an op that stopped: part of that op
            Some(_) if busy_before && self.pending.is_some() => None,
            Some(mode) => {
                repo.ref_state(mode == UndoMode::Files).ok().map(|before| Started { label: op.label(), mode, before })
            }
            None => None,
        };

        let result = repo.execute_with_progress(op, progress);
        let busy_after = repo.state().map(|s| s != RepoState::Clean).unwrap_or(false);

        match start {
            Some(started) if busy_after => self.pending = Some(started),
            // a failed op is recorded too when it changed something (git branch -d deletes the
            // merged branches it was given and refuses the rest); `record` skips no-ops
            Some(started) => self.record(repo, started),
            None if busy_before && !busy_after => {
                if let Some(started) = self.pending.take()
                    && !matches!(op, Op::Abort)
                {
                    self.record(repo, started);
                }
            }
            None => {}
        }
        result
    }

    fn run_undo(&mut self, repo: &Repo, entry: &UndoEntry, progress: &mut dyn FnMut(&str)) -> Result<String> {
        let files = entry.mode == UndoMode::Files;
        let before = repo.ref_state(files)?;
        let out = repo.execute_with_progress(&Op::Undo { entry: Box::new(entry.clone()) }, progress)?;
        let from_undo = self.entries.iter().any(|e| e.id == entry.id);
        self.entries.retain(|e| e.id != entry.id);
        self.redo.retain(|e| e.id != entry.id);
        if let Ok(after) = repo.ref_state(files) {
            self.next_id += 1;
            let reverse = UndoEntry {
                id: self.next_id,
                label: entry.label.clone(),
                mode: entry.mode,
                before,
                after,
                redo: from_undo,
            };
            if from_undo { self.redo.push(reverse) } else { self.entries.push(reverse) }
        }
        Ok(out)
    }

    fn record(&mut self, repo: &Repo, started: Started) {
        let files = started.mode == UndoMode::Files;
        let Ok(after) = repo.ref_state(files) else { return };
        let same = after.same_refs(&started.before)
            && (!files || (after.files == started.before.files && after.index == started.before.index));
        if same {
            return;
        }
        self.next_id += 1;
        self.entries.push(UndoEntry {
            id: self.next_id,
            label: started.label,
            mode: started.mode,
            before: started.before,
            after,
            redo: false,
        });
        self.redo.clear();
        if self.entries.len() > MAX_UNDO {
            self.entries.remove(0);
        }
    }
}

fn short_ref(name: &str) -> &str {
    name.strip_prefix("refs/heads/").or_else(|| name.strip_prefix("refs/tags/")).unwrap_or(name)
}

fn short_id(id: &str) -> &str {
    &id[..id.len().min(7)]
}

/// A git command line that reads its index from `index` instead of the real one.
fn with_index(cli: &GitCli, index: &Path) -> GitCli {
    cli.with_env(&[("GIT_INDEX_FILE", index.to_string_lossy().into_owned())])
}

impl Repo {
    /// HEAD, local branches, tags, upstreams, the stash and the index tree, as undo records them;
    /// with `files`, also a snapshot of the working copy.
    pub fn ref_state(&self, files: bool) -> Result<RefState> {
        let repo = self.git2()?;
        let mut state = RefState {
            branch: repo.find_reference("HEAD")?.symbolic_target()?.map(str::to_string),
            head: repo.head().ok().and_then(|h| h.target()).map(|id| id.to_string()),
            ..Default::default()
        };
        for r in repo.references()?.flatten() {
            let (Ok(name), Some(target)) = (r.name(), r.target()) else { continue };
            if name.starts_with("refs/heads/") || name.starts_with("refs/tags/") {
                state.refs.insert(name.to_string(), target.to_string());
            }
        }
        let config = repo.config()?.snapshot()?;
        let mut entries = config.entries(Some(r"^branch\..*\.(remote|merge)$"))?;
        while let Some(Ok(entry)) = entries.next() {
            let (Ok(key), Ok(value)) = (entry.name(), entry.value()) else { continue };
            let Some(rest) = key.strip_prefix("branch.") else { continue };
            let (branch, field) = if let Some(b) = rest.strip_suffix(".remote") {
                (b, 0)
            } else if let Some(b) = rest.strip_suffix(".merge") {
                (b, 1)
            } else {
                continue;
            };
            let up = state.upstreams.entry(branch.to_string()).or_default();
            if field == 0 { up.0 = Some(value.to_string()) } else { up.1 = Some(value.to_string()) }
        }
        if let Ok(log) = repo.reflog("refs/stash") {
            state.stash = log
                .iter()
                .map(|e| (e.id_new().to_string(), e.message().ok().flatten().unwrap_or("").to_string()))
                .collect();
        }
        let mut index = repo.index()?;
        index.read(true)?;
        state.index = if index.has_conflicts() { None } else { index.write_tree().ok().map(|t| t.to_string()) };
        if files {
            state.files = Some(self.snapshot_files(repo.path())?);
        }
        Ok(state)
    }

    /// A tree of every file that is not ignored, made with a copy of the index so the real one
    /// (and the files) stay untouched.
    fn snapshot_files(&self, git_dir: &Path) -> Result<String> {
        let tmp = git_dir.join("gitout-snapshot-index");
        let real = git_dir.join("index");
        if real.exists() {
            std::fs::copy(&real, &tmp)?;
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
        let cli = with_index(&self.cli().quiet(), &tmp);
        let tree = cli.run(&["add", "-A", "--ignore-errors"]).and_then(|_| cli.run(&["write-tree"]));
        let _ = std::fs::remove_file(&tmp);
        Ok(tree?.stdout.trim().to_string())
    }

    /// Checks that `entry` can be undone: nothing is in progress, and HEAD, every ref it changed,
    /// the stash and (for snapshots) the files are where the op left them. The error says why
    /// not, in words for the user.
    pub fn undo_check(&self, entry: &UndoEntry) -> std::result::Result<UndoPlan, String> {
        match self.state().map_err(|e| e.to_string())? {
            RepoState::Clean => {}
            other => return Err(format!("{}: finish or abort it first.", other.describe())),
        }
        let now = self.ref_state(entry.mode == UndoMode::Files).map_err(|e| e.to_string())?;
        let (before, after) = (&entry.before, &entry.after);
        let repo = self.git2().map_err(|e| e.to_string())?;

        if now.branch != after.branch {
            let was = after.branch.as_deref().map(short_ref).unwrap_or("the detached HEAD");
            return Err(match &now.branch {
                Some(b) => format!("You have checked out {} since: check out {was} again to undo this.", short_ref(b)),
                None => format!("HEAD is detached now: check out {was} again to undo this."),
            });
        }
        if now.branch.is_none() && now.head != after.head {
            return Err("HEAD has moved since.".into());
        }
        let changed = entry.changed_refs();
        for r in &changed {
            let (then, current) = (after.refs.get(*r), now.refs.get(*r));
            if then == current {
                continue;
            }
            let name = short_ref(r);
            let new_commits = match (then, current) {
                (Some(t), Some(c)) => count_new(&repo, t, c),
                _ => None,
            };
            return Err(match new_commits {
                Some(n) => format!(
                    "{name} has {n} new commit{} since: undoing would drop {}.",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "it" } else { "them" }
                ),
                None => format!("{name} has changed since."),
            });
        }
        if before.stash != after.stash && now.stash != after.stash {
            return Err("The stash list has changed since.".into());
        }
        match entry.mode {
            UndoMode::Mixed if now.index != after.index => {
                return Err("You have staged changes since: undoing would unstage them.".into());
            }
            UndoMode::Files if now.files != after.files || now.index != after.index => {
                return Err("You have changed files since: undoing would overwrite them.".into());
            }
            _ => {}
        }

        let mut changes = Vec::new();
        if before.branch != after.branch {
            changes.push(match &before.branch {
                Some(b) => format!("check out {} again", short_ref(b)),
                None => format!("check out {} again (detached)", before.head.as_deref().map(short_id).unwrap_or("?")),
            });
        }
        for r in &changed {
            let name = short_ref(r);
            changes.push(match (before.refs.get(*r), after.refs.get(*r)) {
                (Some(b), Some(a)) => format!("{name}: back to {} (from {})", short_id(b), short_id(a)),
                (Some(b), None) => format!("{name}: restored at {}", short_id(b)),
                (None, _) => format!("{name}: removed"),
            });
        }
        if before.branch.is_none() && after.branch.is_none() && before.head != after.head {
            changes.push(format!("HEAD: back to {}", before.head.as_deref().map(short_id).unwrap_or("?")));
        }
        if before.upstreams != after.upstreams {
            changes.push("branch upstreams as they were".into());
        }
        if before.stash != after.stash {
            changes.push(format!(
                "stash list as it was ({} entr{})",
                before.stash.len(),
                if before.stash.len() == 1 { "y" } else { "ies" }
            ));
        }
        let touches_files = match entry.mode {
            UndoMode::Files => {
                changes.push("files and staged changes as they were".into());
                true
            }
            UndoMode::Mixed => true,
            UndoMode::Keep => before.head != after.head,
            UndoMode::Soft => false,
        };

        let mut pushed_to = BTreeSet::new();
        for r in changed.iter().filter(|r| r.starts_with("refs/heads/")) {
            let Some(a) = after.refs.get(*r).and_then(|a| Oid::from_str(a).ok()) else { continue };
            let b = before.refs.get(*r).and_then(|b| Oid::from_str(b).ok());
            // commits the undo takes off the branch: those in `after` that `before` lacks
            if b.is_none() || b.is_some_and(|b| b == a || repo.graph_descendant_of(b, a).unwrap_or(false)) {
                continue;
            }
            for (remote, _) in repo.branches(Some(BranchType::Remote)).map_err(|e| e.to_string())?.flatten() {
                let rr = remote.get();
                if rr.symbolic_target_bytes().is_some() {
                    continue;
                }
                if rr.target().is_some_and(|t| t == a || repo.graph_descendant_of(t, a).unwrap_or(false)) {
                    pushed_to.insert(rr.shorthand().unwrap_or("?").to_string());
                }
            }
        }

        Ok(UndoPlan { label: entry.label.clone(), changes, pushed_to: pushed_to.into_iter().collect(), touches_files })
    }

    /// Reverses `entry` (see `undo_check`).
    pub(crate) fn undo(&self, entry: &UndoEntry) -> Result<String> {
        self.undo_check(entry).map_err(Error::other)?;
        let cli = self.cli();
        let (before, after) = (&entry.before, &entry.after);
        let mut out = String::new();
        let mut run = |args: &[&str]| -> Result<()> {
            out.push_str(&cli.run(args)?.text());
            Ok(())
        };
        let zero = Oid::ZERO_SHA1.to_string();
        let set_ref = |run: &mut dyn FnMut(&[&str]) -> Result<()>, r: &str| -> Result<()> {
            match (before.refs.get(r), after.refs.get(r)) {
                (Some(b), Some(a)) => run(&["update-ref", r, b, a]),
                (Some(b), None) => run(&["update-ref", r, b, &zero]),
                (None, Some(a)) => run(&["update-ref", "-d", r, a]),
                (None, None) => Ok(()),
            }
        };

        if entry.mode == UndoMode::Files {
            // refs and HEAD move without touching files; then the snapshot puts every file back
            for r in entry.changed_refs() {
                set_ref(&mut run, r)?;
            }
            if before.branch != after.branch || (before.branch.is_none() && before.head != after.head) {
                match (&before.branch, &before.head) {
                    (Some(b), _) => run(&["symbolic-ref", "HEAD", b])?,
                    (None, Some(id)) => run(&["update-ref", "--no-deref", "HEAD", id])?,
                    (None, None) => {}
                }
            }
        } else {
            let switch = before.branch != after.branch;
            let checked_out = after.branch.as_deref();
            for r in entry.changed_refs() {
                if Some(r.as_str()) != checked_out {
                    set_ref(&mut run, r)?;
                }
            }
            if switch {
                match (&before.branch, &before.head) {
                    (Some(b), _) => run(&["checkout", "-q", short_ref(b)])?,
                    (None, Some(id)) => run(&["checkout", "-q", "--detach", id])?,
                    (None, None) => {}
                }
                if let Some(b) = checked_out {
                    set_ref(&mut run, b)?;
                }
            } else if before.head != after.head {
                match (&before.head, entry.mode) {
                    (Some(b), UndoMode::Keep) if before.branch.is_some() => run(&["reset", "-q", "--keep", b])?,
                    (Some(b), UndoMode::Keep) => run(&["checkout", "-q", "--detach", b])?,
                    (Some(b), _) => run(&["reset", "-q", "--soft", b])?,
                    // the op made the branch's first commit: the branch goes, the files stay staged
                    (None, _) => {
                        if let Some(b) = checked_out {
                            set_ref(&mut run, b)?;
                        }
                    }
                }
                if entry.mode == UndoMode::Mixed
                    && let Some(tree) = &before.index
                {
                    run(&["read-tree", tree])?;
                }
            }
        }

        // upstream config of branches whose upstream the op changed
        let branches: BTreeSet<&String> = before.upstreams.keys().chain(after.upstreams.keys()).collect();
        for b in branches {
            let (was, is) = (before.upstreams.get(b), after.upstreams.get(b));
            if was == is {
                continue;
            }
            let (remote, merge) = was.cloned().unwrap_or_default();
            for (field, value) in [("remote", remote), ("merge", merge)] {
                let key = format!("branch.{b}.{field}");
                match value {
                    Some(v) => run(&["config", &key, &v])?,
                    None => {
                        let _ = cli.run(&["config", "--unset", &key]);
                    }
                }
            }
        }

        // the stash list: drop entries until what is left ends the old list, then store the rest
        if before.stash != after.stash {
            let common = before.stash.iter().rev().zip(after.stash.iter().rev()).take_while(|(a, b)| a == b).count();
            for _ in common..after.stash.len() {
                run(&["stash", "drop", "-q", "stash@{0}"])?;
            }
            for (id, message) in before.stash[..before.stash.len() - common].iter().rev() {
                run(&["stash", "store", "-q", "-m", message, id])?;
            }
        }

        if entry.mode == UndoMode::Files {
            if let (Some(from), Some(to)) = (&after.files, &before.files) {
                self.restore_files(from, to)?;
            }
            if let Some(tree) = &before.index {
                run(&["read-tree", tree])?;
            }
            let _ = cli.quiet().run(&["update-index", "-q", "--refresh"]);
        }
        Ok(out)
    }

    /// Makes the working copy, which matches the snapshot `from`, match `to`: only the files that
    /// differ are written or removed.
    fn restore_files(&self, from: &str, to: &str) -> Result<()> {
        let cli = self.cli();
        let diff = cli.run(&["diff-tree", "-r", "-z", "--no-renames", "--name-status", from, to])?.stdout;
        let mut fields = diff.split('\0').filter(|f| !f.is_empty());
        let (mut write, mut remove) = (Vec::new(), Vec::new());
        while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
            if status.starts_with('D') { remove.push(path.to_string()) } else { write.push(path.to_string()) }
        }
        let workdir = cli.workdir().to_path_buf();
        for p in &remove {
            let file = workdir.join(p);
            let _ = std::fs::remove_file(&file);
            // and folders left empty
            let mut dir = file.parent();
            while let Some(d) = dir {
                if d == workdir || std::fs::remove_dir(d).is_err() {
                    break;
                }
                dir = d.parent();
            }
        }
        if !write.is_empty() {
            let git_dir = self.git2()?.path().to_path_buf();
            let tmp = git_dir.join("gitout-restore-index");
            let tmp_cli = with_index(cli, &tmp);
            let result = tmp_cli.run(&["read-tree", to]).and_then(|_| {
                let mut paths = write.join("\0");
                paths.push('\0');
                tmp_cli.run_with_stdin(&["checkout-index", "-f", "-z", "--stdin"], paths.as_bytes())
            });
            let _ = std::fs::remove_file(&tmp);
            result?;
        }
        Ok(())
    }
}

/// How many commits `current` has that `then` lacks, when `current` is `then` plus new commits.
fn count_new(repo: &git2::Repository, then: &str, current: &str) -> Option<usize> {
    let (then, current) = (Oid::from_str(then).ok()?, Oid::from_str(current).ok()?);
    if !repo.graph_descendant_of(current, then).ok()? {
        return None;
    }
    repo.graph_ahead_behind(current, then).ok().map(|(ahead, _)| ahead)
}
