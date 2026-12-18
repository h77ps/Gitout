//! Undo: a journal of what ops changed, and reversing the newest one.
//!
//! Before an op runs, [`UndoJournal::run`] records HEAD, the local branches and tags, and the
//! index; afterwards it records them again. Undo puts back what differs, after
//! [`Repo::undo_check`] has made sure nothing moved since (so later work, including work done in a
//! terminal, is never thrown away). An op that stops on a conflict stays pending until it is
//! finished (one entry, under its own name) or aborted (none).

use std::collections::{BTreeMap, BTreeSet};

use git2::{BranchType, Oid};

use crate::error::{Error, Result};
use crate::model::{RepoState, ResetMode};
use crate::ops::Op;
use crate::repo::Repo;

/// How many entries the journal keeps.
pub const MAX_UNDO: usize = 50;

/// What undo compares and puts back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefState {
    /// Full name of the checked-out branch (`refs/heads/main`); `None` when HEAD is detached.
    pub branch: Option<String>,
    /// The commit HEAD points at; `None` on an unborn branch.
    pub head: Option<String>,
    /// `refs/heads/*` and `refs/tags/*`, full name to target.
    pub refs: BTreeMap<String, String>,
    /// Tree of the index; `None` while it has conflicts.
    pub index: Option<String>,
}

impl RefState {
    /// Same branches, tags and HEAD (the index is not compared).
    fn same_refs(&self, other: &RefState) -> bool {
        self.branch == other.branch && self.head == other.head && self.refs == other.refs
    }
}

/// How undo moves the checked-out branch back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoMode {
    /// The op left the files alone (commit, amend, uncommit, reset --soft): `reset --soft`.
    Soft,
    /// The op reset the index (reset --mixed): `reset --soft`, then the index as it was.
    Mixed,
    /// The files followed the branch (merge, rebase, pull…): `reset --keep`, which refuses
    /// rather than overwrite local changes.
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoEntry {
    pub id: u64,
    /// The op's label, e.g. "Merge feature".
    pub label: String,
    pub mode: UndoMode,
    pub before: RefState,
    pub after: RefState,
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
}

/// An op that has started and is not finished yet (stopped on a conflict).
#[derive(Debug, Clone)]
struct Started {
    label: String,
    mode: UndoMode,
    before: RefState,
}

/// The undo entries of one repository, newest last. Kept in memory only.
#[derive(Debug, Default)]
pub struct UndoJournal {
    entries: Vec<UndoEntry>,
    pending: Option<Started>,
    next_id: u64,
}

/// How undo reverses `op`, or `None` when the journal does not record it.
pub fn undo_mode(op: &Op) -> Option<UndoMode> {
    match op {
        Op::Commit { .. } | Op::Uncommit { .. } => Some(UndoMode::Soft),
        Op::Reset { mode: ResetMode::Soft, .. } => Some(UndoMode::Soft),
        Op::Reset { mode: ResetMode::Mixed, .. } => Some(UndoMode::Mixed),
        Op::Merge { .. }
        | Op::Rebase { .. }
        | Op::InteractiveRebase { .. }
        | Op::CherryPick { .. }
        | Op::Revert { .. }
        | Op::Squash { .. }
        | Op::Pull { .. } => Some(UndoMode::Keep),
        _ => None,
    }
}

impl UndoJournal {
    /// The entry undo would reverse next.
    pub fn top(&self) -> Option<&UndoEntry> {
        self.entries.last()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Runs `op`, recording it when it changes what undo can put back. `Op::Undo` removes its
    /// entry once it succeeds.
    pub fn run(&mut self, repo: &Repo, op: &Op, progress: &mut dyn FnMut(&str)) -> Result<String> {
        let busy_before = repo.state().map(|s| s != RepoState::Clean).unwrap_or(false);
        if !busy_before {
            // finished or aborted outside Oxigit
            self.pending = None;
        }
        let start = match (op, undo_mode(op)) {
            (Op::Undo { .. }, _) | (_, None) => None,
            // committing a merge, or other steps of an op that stopped: part of that op
            _ if busy_before && self.pending.is_some() => None,
            (_, Some(mode)) => repo.ref_state().ok().map(|before| Started { label: op.label(), mode, before }),
        };

        let result = repo.execute_with_progress(op, progress);
        let busy_after = repo.state().map(|s| s != RepoState::Clean).unwrap_or(false);

        if let Op::Undo { entry } = op {
            if result.is_ok() {
                self.entries.retain(|e| e.id != entry.id);
            }
            return result;
        }
        match start {
            Some(started) if busy_after => self.pending = Some(started),
            Some(started) if result.is_ok() => self.record(repo, started),
            Some(_) => {}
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

    fn record(&mut self, repo: &Repo, started: Started) {
        let Ok(after) = repo.ref_state() else { return };
        if after.same_refs(&started.before) {
            return;
        }
        self.next_id += 1;
        self.entries.push(UndoEntry {
            id: self.next_id,
            label: started.label,
            mode: started.mode,
            before: started.before,
            after,
        });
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

impl Repo {
    /// HEAD, local branches, tags and the index tree, as undo records them.
    pub fn ref_state(&self) -> Result<RefState> {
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
        let mut index = repo.index()?;
        index.read(true)?;
        state.index = if index.has_conflicts() { None } else { index.write_tree().ok().map(|t| t.to_string()) };
        Ok(state)
    }

    /// Checks that `entry` can be undone: nothing is in progress, HEAD is where the op left it and
    /// every ref it changed still points where the op left it. The error says why not, in words
    /// for the user.
    pub fn undo_check(&self, entry: &UndoEntry) -> std::result::Result<UndoPlan, String> {
        match self.state().map_err(|e| e.to_string())? {
            RepoState::Clean => {}
            other => return Err(format!("{}: finish or abort it first.", other.describe())),
        }
        let now = self.ref_state().map_err(|e| e.to_string())?;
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
        if entry.mode == UndoMode::Mixed && now.index != after.index {
            return Err("You have staged changes since: undoing the reset would unstage them.".into());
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
                (None, _) => format!("{name}: removed (this made it)"),
            });
        }
        if before.branch.is_none() && after.branch.is_none() && before.head != after.head {
            changes.push(format!("HEAD: back to {}", before.head.as_deref().map(short_id).unwrap_or("?")));
        }

        let mut pushed_to = BTreeSet::new();
        for r in changed.iter().filter(|r| r.starts_with("refs/heads/")) {
            let Some(a) = after.refs.get(*r).and_then(|a| Oid::from_str(a).ok()) else { continue };
            let b = before.refs.get(*r).and_then(|b| Oid::from_str(b).ok());
            // commits the undo takes off the branch: those in `after` that `before` lacks
            if b.is_some_and(|b| b == a || repo.graph_descendant_of(b, a).unwrap_or(false)) {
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

        Ok(UndoPlan { label: entry.label.clone(), changes, pushed_to: pushed_to.into_iter().collect() })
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

        let switch = before.branch != after.branch;
        let checked_out = after.branch.as_deref();
        for r in entry.changed_refs() {
            if Some(r.as_str()) != checked_out {
                set_ref(&mut run, r)?;
            }
        }
        if switch {
            match (&before.branch, &before.head) {
                (Some(b), _) => run(&["checkout", short_ref(b)])?,
                (None, Some(id)) => run(&["checkout", "--detach", id])?,
                (None, None) => {}
            }
            if let Some(b) = checked_out {
                set_ref(&mut run, b)?;
            }
        } else if before.head != after.head {
            match (&before.head, entry.mode) {
                (Some(b), UndoMode::Soft | UndoMode::Mixed) => run(&["reset", "-q", "--soft", b])?,
                (Some(b), UndoMode::Keep) => run(&["reset", "-q", "--keep", b])?,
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
        Ok(out)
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
