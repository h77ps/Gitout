//! Background thread per repository: the UI sends [`Request`]s and drains
//! [`Response`]s each frame, so git never blocks rendering.

use gitout_core::undo::{UndoEntry, UndoJournal, UndoPlan};
use std::sync::Arc;
use std::thread;

use crossbeam_channel::{Receiver, Sender, unbounded};
use gitout_core::model::{CommitInfo, DiffTarget, FileDiff, LogData, RepoSnapshot, TodoItem};
use gitout_core::{CommandRecord, Op, Repo};

use crate::highlight::{self, Highlighted, Span};
use crate::views::sxs::{self, SplitRow};
use gitout_core::merge::Merge3;
use gitout_core::model::{ConflictVersions, FileVersions};
use gitout_core::textdiff::{self, SideBySide};

#[derive(Debug, Clone)]
pub enum Request {
    /// Reload snapshot and history.
    Refresh,
    /// The branch (a full ref, like `refs/heads/feature`) whose history the log shows while it shows one
    /// history; `None` is HEAD's.
    FollowBranch(Option<String>),
    LoadCommit {
        id: String,
    },
    LoadWorkingDiff {
        path: String,
        staged: bool,
    },
    LoadRebaseTodo {
        base: Option<String>,
    },
    /// Compare `other` against `base` (see `Repo::compare`).
    LoadCompare {
        base: String,
        other: String,
    },
    /// Can these commits be squashed? (`Repo::squash_check`)
    CheckSquash {
        commits: Vec<String>,
    },
    /// Can the newest undo (or redo) entry be applied? `id`, when given, must be that entry (an
    /// Undo button on a toast names the op it belongs to).
    CheckUndo {
        redo: bool,
        id: Option<u64>,
    },
    /// HEAD's reflog, for the HEAD history window.
    LoadReflog,
    /// Can `commit` be uncommitted? (`Repo::uncommit_check`)
    CheckUncommit {
        commit: String,
    },
    /// Load the three versions of a conflicted file for the built-in merge tool.
    LoadConflict {
        path: String,
    },
    /// Load both versions of a file for the built-in diff tool.
    LoadFileVersions {
        target: DiffTarget,
        path: String,
        ignore_whitespace: bool,
    },
    /// Open a file in the external diff tool, without waiting for it.
    LaunchDiffTool {
        target: DiffTarget,
        path: String,
        tool: Option<String>,
    },
    Run(Op),
    SetOptions(Options),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub log_limit: usize,
    /// Include remote branches in the log.
    pub log_remotes: bool,
    /// Only the history of HEAD in the log.
    pub log_head_only: bool,
    pub context_lines: u32,
    pub dark: bool,
    pub highlight: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            log_limit: 5000,
            log_remotes: true,
            log_head_only: true,
            context_lines: 3,
            dark: true,
            highlight: true,
        }
    }
}

/// A diff with optional syntax highlighting, ready to render.
#[derive(Debug, Clone)]
pub struct DiffData {
    pub diff: FileDiff,
    pub highlight: Option<Highlighted>,
    /// Rows for side-by-side display.
    pub split: Vec<SplitRow>,
    /// The characters that changed in each removed or added line paired with another, by
    /// `(hunk, line)`, as byte ranges: marked in the unified view as they are side by side.
    pub line_words: std::collections::HashMap<(usize, usize), Vec<std::ops::Range<usize>>>,
}

impl DiffData {
    pub fn new(diff: FileDiff, highlight: Option<Highlighted>) -> Self {
        let split = sxs::split_rows(&diff);
        let line_words = sxs::line_words(&split);
        DiffData { diff, highlight, split, line_words }
    }
}

/// A conflicted file for the built-in merge tool.
#[derive(Debug, Clone)]
pub struct MergeToolData {
    pub merge: Merge3,
    pub ours_label: String,
    pub theirs_label: String,
    /// Display lines (without terminators) and their highlighting.
    pub ours_lines: Vec<String>,
    pub theirs_lines: Vec<String>,
    pub ours_highlight: Option<Vec<Vec<Span>>>,
    pub theirs_highlight: Option<Vec<Vec<Span>>>,
}

impl MergeToolData {
    pub fn build(v: ConflictVersions, o: &Options) -> Result<MergeToolData, String> {
        let (ours, theirs) = match (v.ours, v.theirs) {
            (Some(o), Some(t)) => (o, t),
            (None, _) => return Err(format!("{} was deleted on our side; use ours or theirs instead", v.path)),
            (_, None) => return Err(format!("{} was deleted on their side; use ours or theirs instead", v.path)),
        };
        let lines = |t: &str| -> Vec<String> {
            textdiff::split_lines(t).into_iter().map(|l| textdiff::display_line(l).to_string()).collect()
        };
        let (ours_lines, theirs_lines) = (lines(&ours), lines(&theirs));
        let hl = |l: &[String]| if o.highlight { highlight::highlight_lines(&v.path, l, o.dark) } else { None };
        Ok(MergeToolData {
            ours_highlight: hl(&ours_lines),
            theirs_highlight: hl(&theirs_lines),
            merge: Merge3::new(v.base.unwrap_or_default(), ours, theirs),
            ours_label: v.ours_label,
            theirs_label: v.theirs_label,
            ours_lines,
            theirs_lines,
        })
    }
}

/// Both versions of a file, aligned for the built-in diff tool.
#[derive(Debug, Clone)]
pub struct FileToolData {
    pub old_label: String,
    pub new_label: String,
    /// Whether each side exists (a missing side shows as empty).
    pub old_exists: bool,
    pub new_exists: bool,
    /// Lines without terminators.
    pub old_lines: Vec<String>,
    pub new_lines: Vec<String>,
    pub old_highlight: Option<Vec<Vec<Span>>>,
    pub new_highlight: Option<Vec<Vec<Span>>>,
    pub rows: SideBySide,
    pub max_chars: usize,
}

impl FileToolData {
    pub fn build(v: FileVersions, ignore_whitespace: bool, o: &Options) -> FileToolData {
        let (old, new) = (v.old.as_deref().unwrap_or(""), v.new.as_deref().unwrap_or(""));
        let lines = |t: &str| -> Vec<String> {
            textdiff::split_lines(t).into_iter().map(|l| textdiff::display_line(l).to_string()).collect()
        };
        let (old_lines, new_lines) = (lines(old), lines(new));
        let hl = |l: &[String]| if o.highlight { highlight::highlight_lines(&v.path, l, o.dark) } else { None };
        let max_chars = sxs::max_chars(old_lines.iter().chain(&new_lines).map(String::as_str));
        FileToolData {
            rows: textdiff::side_by_side(old, new, ignore_whitespace),
            old_highlight: hl(&old_lines),
            new_highlight: hl(&new_lines),
            old_exists: v.old.is_some(),
            new_exists: v.new.is_some(),
            old_label: v.old_label,
            new_label: v.new_label,
            old_lines,
            new_lines,
            max_chars,
        }
    }
}

/// A comparison with its diffs prepared for rendering.
#[derive(Debug, Clone)]
pub struct CompareData {
    pub base: String,
    pub other: String,
    pub merge_base: Option<String>,
    pub ahead: Vec<CommitInfo>,
    pub behind: Vec<CommitInfo>,
    pub ahead_count: usize,
    pub behind_count: usize,
    pub files: Vec<DiffData>,
}

#[derive(Debug)]
pub enum Response {
    Snapshot(Box<RepoSnapshot>),
    Log(Box<LogData>),
    Commit {
        info: Box<CommitInfo>,
        files: Vec<DiffData>,
    },
    WorkingDiff {
        path: String,
        staged: bool,
        diff: Option<DiffData>,
    },
    FileTool {
        target: DiffTarget,
        path: String,
        data: Result<Box<FileToolData>, String>,
    },
    MergeTool {
        path: String,
        data: Result<Box<MergeToolData>, String>,
    },
    RebaseTodo {
        base: Option<String>,
        items: Vec<TodoItem>,
    },
    Compare(Box<CompareData>),
    /// Whether `commits` can be squashed (with the remote branches that already have them), and
    /// why not.
    SquashCheck {
        commits: Vec<String>,
        result: Result<Vec<String>, String>,
    },
    /// Whether the newest commit can be uncommitted, and why not.
    UncommitCheck(Result<gitout_core::model::UncommitPlan, String>),
    OpStarted(String),
    Progress(String),
    OpFinished {
        op: Op,
        result: Result<String, String>,
        /// The undo entry this op made, if it made one.
        recorded: Option<u64>,
    },
    /// The journal after an op: what undo and redo would do next, and the undo labels, newest first.
    UndoState(UndoState),
    Reflog(Vec<gitout_core::model::ReflogEntry>),
    /// The entry to undo or redo and what that will do, or why it can't be done.
    UndoCheck(Result<(Box<UndoEntry>, UndoPlan), String>),
    Command(CommandRecord),
    Error(String),
}

pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// What the toolbar and menus show for undo and redo: entry ids and labels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UndoState {
    pub undo: Option<(u64, String)>,
    pub redo: Option<(u64, String)>,
    /// Labels of the undo entries, newest first.
    pub history: Vec<String>,
}

impl UndoState {
    fn of(j: &UndoJournal) -> Self {
        UndoState {
            undo: j.top().map(|e| (e.id, e.label.clone())),
            redo: j.redo_top().map(|e| (e.id, e.label.clone())),
            history: j.entries().map(|e| e.label.clone()).collect(),
        }
    }
}

/// The entry to undo (or redo) and its check.
fn check_undo(repo: &Repo, j: &UndoJournal, redo: bool, id: Option<u64>) -> Result<(Box<UndoEntry>, UndoPlan), String> {
    let what = if redo { "redo" } else { "undo" };
    let entry = if redo { j.redo_top() } else { j.top() }.ok_or_else(|| format!("Nothing to {what}."))?;
    if id.is_some_and(|id| id != entry.id) {
        return Err(format!("That is no longer the last thing done: {what} \"{}\" first.", entry.label));
    }
    let plan = repo.undo_check(entry).map_err(|e| format!("Can't {what} \"{}\": {e}", entry.label))?;
    Ok((Box::new(entry.clone()), plan))
}

pub struct Worker {
    tx: Sender<Request>,
    rx: Receiver<Response>,
}

impl Worker {
    /// Spawns the worker thread. `notify` is called after every response
    /// (used to request a repaint).
    pub fn spawn(mut repo: Repo, options: Options, notify: Notify) -> Worker {
        let (req_tx, req_rx) = unbounded::<Request>();
        let (resp_tx, resp_rx) = unbounded::<Response>();
        {
            let tx = resp_tx.clone();
            let n = notify.clone();
            let name = repo.name();
            repo.set_logger(Some(Arc::new(move |rec: &CommandRecord| {
                crate::logging::log_command(&name, rec);
                let _ = tx.send(Response::Command(rec.clone()));
                n();
            })));
        }
        thread::Builder::new()
            .name(format!("gitout-worker-{}", repo.name()))
            .spawn(move || run(repo, options, req_rx, resp_tx, notify))
            .expect("spawn worker thread");
        Worker { tx: req_tx, rx: resp_rx }
    }

    pub fn send(&self, req: Request) {
        let _ = self.tx.send(req);
    }

    /// A sender for other threads (e.g. the file watcher).
    pub fn sender(&self) -> Sender<Request> {
        self.tx.clone()
    }

    pub fn try_iter(&self) -> impl Iterator<Item = Response> + '_ {
        self.rx.try_iter()
    }

    /// Blocking receive with timeout (for tests).
    #[cfg(test)]
    pub fn recv_timeout(&self, d: std::time::Duration) -> Option<Response> {
        self.rx.recv_timeout(d).ok()
    }
}

fn diff_data(diff: FileDiff, o: &Options) -> DiffData {
    let hl = if o.highlight { highlight::highlight_diff(&diff, o.dark) } else { None };
    DiffData::new(diff, hl)
}

fn run(repo: Repo, mut opts: Options, rx: Receiver<Request>, tx: Sender<Response>, notify: Notify) {
    let send = |r: Response| {
        let _ = tx.send(r);
        notify();
    };
    // ops go through the journal, so they can be undone
    let mut journal = UndoJournal::default();
    let mut follow: Option<String> = None;
    while let Ok(first) = rx.recv() {
        // Coalesce queued requests: one refresh per batch, after any ops.
        let mut batch = vec![first];
        batch.extend(rx.try_iter());
        let mut refresh = false;
        for req in batch {
            match req {
                Request::Refresh => refresh = true,
                Request::FollowBranch(b) => {
                    refresh |= b != follow && opts.log_head_only;
                    follow = b;
                }
                Request::SetOptions(o) => {
                    refresh |= o.log_limit != opts.log_limit
                        || o.log_remotes != opts.log_remotes
                        || o.log_head_only != opts.log_head_only;
                    opts = o;
                }
                Request::Run(op) => {
                    send(Response::OpStarted(op.label()));
                    let top = journal.top().map(|e| e.id);
                    let result = journal
                        .run(&repo, &op, &mut |line| send(Response::Progress(line.to_string())))
                        .map_err(|e| e.to_string());
                    let new_top = journal.top().map(|e| e.id);
                    let recorded = new_top.filter(|_| new_top != top && !matches!(op, Op::Undo { .. }));
                    send(Response::OpFinished { op, result, recorded });
                    send(Response::UndoState(UndoState::of(&journal)));
                    refresh = true;
                }
                Request::LoadCommit { id } => {
                    match (repo.commit_info(&id), repo.commit_diff(&id, opts.context_lines)) {
                        (Ok(info), Ok(files)) => send(Response::Commit {
                            info: Box::new(info),
                            files: files.into_iter().map(|f| diff_data(f, &opts)).collect(),
                        }),
                        (Err(e), _) | (_, Err(e)) => send(Response::Error(e.to_string())),
                    }
                }
                Request::LoadWorkingDiff { path, staged } => {
                    let r = if staged {
                        repo.diff_staged(&path, opts.context_lines)
                    } else {
                        repo.diff_unstaged(&path, opts.context_lines)
                    };
                    match r {
                        Ok(d) => send(Response::WorkingDiff { path, staged, diff: d.map(|d| diff_data(d, &opts)) }),
                        Err(e) => send(Response::Error(e.to_string())),
                    }
                }
                Request::LoadCompare { base, other } => match repo.compare(&base, &other, opts.context_lines) {
                    Ok(c) => send(Response::Compare(Box::new(CompareData {
                        base: c.base,
                        other: c.other,
                        merge_base: c.merge_base,
                        ahead: c.ahead,
                        behind: c.behind,
                        ahead_count: c.ahead_count,
                        behind_count: c.behind_count,
                        files: c.files.into_iter().map(|f| diff_data(f, &opts)).collect(),
                    }))),
                    Err(e) => send(Response::Error(e.to_string())),
                },
                Request::CheckSquash { commits } => {
                    let result = repo.squash_check(&commits).map(|plan| plan.pushed_to);
                    send(Response::SquashCheck { commits, result });
                }
                Request::LoadReflog => match repo.reflog("HEAD", crate::views::reflog::LIMIT) {
                    Ok(log) => send(Response::Reflog(log)),
                    Err(e) => send(Response::Error(e.to_string())),
                },
                Request::CheckUndo { redo, id } => send(Response::UndoCheck(check_undo(&repo, &journal, redo, id))),
                Request::CheckUncommit { commit } => send(Response::UncommitCheck(repo.uncommit_check(&commit))),
                Request::LoadConflict { path } => {
                    let data = repo
                        .conflict_versions(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|v| MergeToolData::build(v, &opts))
                        .map(Box::new);
                    send(Response::MergeTool { path, data });
                }
                Request::LoadFileVersions { target, path, ignore_whitespace } => {
                    let data = repo
                        .file_versions(&target, &path)
                        .map(|v| Box::new(FileToolData::build(v, ignore_whitespace, &opts)))
                        .map_err(|e| e.to_string());
                    send(Response::FileTool { target, path, data });
                }
                Request::LaunchDiffTool { target, path, tool } => {
                    match repo.launch_difftool(&target, &path, tool.as_deref()) {
                        Ok(handle) => {
                            // Report a failure once the tool exits, without blocking this thread.
                            let (tx, notify) = (tx.clone(), notify.clone());
                            thread::spawn(move || {
                                let err = match handle.join() {
                                    Ok(Ok(())) => return,
                                    Ok(Err(e)) => e.to_string(),
                                    Err(_) => "diff tool thread panicked".into(),
                                };
                                let _ = tx.send(Response::Error(format!("Diff tool for {path}: {err}")));
                                notify();
                            });
                        }
                        Err(e) => send(Response::Error(e.to_string())),
                    }
                }
                Request::LoadRebaseTodo { base } => match repo.rebase_todo(base.as_deref()) {
                    Ok(items) => send(Response::RebaseTodo { base, items }),
                    Err(e) => send(Response::Error(e.to_string())),
                },
            }
        }
        if refresh {
            match repo.snapshot() {
                Ok(s) => send(Response::Snapshot(Box::new(s))),
                Err(e) => send(Response::Error(e.to_string())),
            }
            let only = opts.log_head_only.then(|| follow.as_deref().unwrap_or("HEAD"));
            let log = match repo.log_with(opts.log_limit, opts.log_remotes, only) {
                // the followed branch is gone: HEAD's history, until the tab notices
                Err(_) if only != Some("HEAD") && opts.log_head_only => {
                    repo.log_with(opts.log_limit, opts.log_remotes, Some("HEAD"))
                }
                l => l,
            };
            match log {
                Ok(l) => send(Response::Log(Box::new(l))),
                Err(e) => send(Response::Error(e.to_string())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;

    fn git(dir: &std::path::Path, args: &[&str]) {
        let ok = Command::new("git").args(args).current_dir(dir).status().unwrap().success();
        assert!(ok, "git {args:?}");
    }

    fn repo() -> (tempfile::TempDir, Repo) {
        let d = tempfile::TempDir::new().unwrap();
        git(d.path(), &["init", "-q", "-b", "main"]);
        git(d.path(), &["config", "user.name", "T"]);
        git(d.path(), &["config", "user.email", "t@e.com"]);
        git(d.path(), &["config", "commit.gpgsign", "false"]);
        std::fs::write(d.path().join("a.rs"), "fn main() {}\n").unwrap();
        git(d.path(), &["add", "."]);
        git(d.path(), &["commit", "-q", "-m", "init"]);
        let r = Repo::open(d.path()).unwrap();
        (d, r)
    }

    /// Collect responses until `pred` matches one (or time out).
    fn wait_for(w: &Worker, mut pred: impl FnMut(&Response) -> bool) -> Vec<Response> {
        let mut seen = Vec::new();
        while let Some(r) = w.recv_timeout(Duration::from_secs(10)) {
            let done = pred(&r);
            seen.push(r);
            if done {
                return seen;
            }
        }
        panic!("timed out; saw {seen:?}");
    }

    #[test]
    fn refresh_sends_snapshot_and_log() {
        let (_d, r) = repo();
        let w = Worker::spawn(r, Options::default(), Arc::new(|| {}));
        w.send(Request::Refresh);
        let seen = wait_for(&w, |r| matches!(r, Response::Log(_)));
        assert!(seen.iter().any(|r| matches!(r, Response::Snapshot(s) if s.branches.len() == 1)));
        assert!(matches!(seen.last(), Some(Response::Log(l)) if l.commits.len() == 1));
    }

    #[test]
    fn run_op_reports_and_refreshes() {
        let (d, r) = repo();
        std::fs::write(d.path().join("b.txt"), "b\n").unwrap();
        let w = Worker::spawn(r, Options::default(), Arc::new(|| {}));
        w.send(Request::Run(Op::Stage { paths: vec!["b.txt".into()] }));
        let seen = wait_for(&w, |r| matches!(r, Response::Snapshot(_)));
        assert!(seen.iter().any(|r| matches!(r, Response::OpStarted(_))));
        assert!(seen.iter().any(|r| matches!(r, Response::Command(c) if c.args[0] == "add")));
        assert!(seen.iter().any(|r| matches!(r, Response::OpFinished { result: Ok(_), .. })));
        match seen.last() {
            Some(Response::Snapshot(s)) => assert_eq!(s.status.staged.len(), 1),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn ops_are_recorded_and_undo_is_checked_first() {
        let (d, r) = repo();
        std::fs::write(d.path().join("b.txt"), "b\n").unwrap();
        let w = Worker::spawn(r, Options::default(), Arc::new(|| {}));
        w.send(Request::Run(Op::Stage { paths: vec!["b.txt".into()] }));
        let seen = wait_for(&w, |r| matches!(r, Response::UndoState(_)));
        assert!(
            seen.iter().any(|r| matches!(r, Response::OpFinished { recorded: None, .. })),
            "staging is not recorded"
        );

        let commit =
            Op::Commit { message: "b".into(), amend: false, signoff: false, allow_empty: false, only: Vec::new() };
        w.send(Request::Run(commit));
        let seen = wait_for(&w, |r| matches!(r, Response::UndoState(_)));
        let id = match seen.iter().find(|r| matches!(r, Response::OpFinished { .. })) {
            Some(Response::OpFinished { recorded: Some(id), .. }) => *id,
            other => panic!("{other:?}"),
        };
        match seen.last() {
            Some(Response::UndoState(s)) => {
                assert_eq!(s.undo, Some((id, "Commit".to_string())));
                assert_eq!(s.redo, None);
                assert_eq!(s.history, ["Commit"]);
            }
            other => panic!("{other:?}"),
        }

        // an undo button for an entry that is no longer the newest is refused
        w.send(Request::CheckUndo { redo: false, id: Some(id + 100) });
        let seen = wait_for(&w, |r| matches!(r, Response::UndoCheck(_)));
        assert!(matches!(seen.last(), Some(Response::UndoCheck(Err(e))) if e.contains("no longer")));

        w.send(Request::CheckUndo { redo: false, id: Some(id) });
        let seen = wait_for(&w, |r| matches!(r, Response::UndoCheck(_)));
        let entry = match seen.last() {
            Some(Response::UndoCheck(Ok((entry, plan)))) => {
                assert!(!plan.touches_files, "undoing a commit leaves the files alone");
                entry.clone()
            }
            other => panic!("{other:?}"),
        };
        w.send(Request::Run(Op::Undo { entry }));
        let seen = wait_for(&w, |r| matches!(r, Response::UndoState(_)));
        match seen.last() {
            Some(Response::UndoState(s)) => {
                assert_eq!(s.undo, None);
                assert_eq!(s.redo.as_ref().map(|r| r.1.as_str()), Some("Commit"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn failed_op_reports_error() {
        let (_d, r) = repo();
        let w = Worker::spawn(r, Options::default(), Arc::new(|| {}));
        w.send(Request::Run(Op::Checkout { target: "nope".into() }));
        let seen = wait_for(&w, |r| matches!(r, Response::OpFinished { .. }));
        assert!(matches!(seen.last(), Some(Response::OpFinished { result: Err(_), .. })));
    }

    #[test]
    fn loads_diffs_with_highlighting() {
        let (d, r) = repo();
        std::fs::write(d.path().join("a.rs"), "fn main() { let x = 1; }\n").unwrap();
        let w = Worker::spawn(r, Options::default(), Arc::new(|| {}));
        w.send(Request::LoadWorkingDiff { path: "a.rs".into(), staged: false });
        let seen = wait_for(&w, |r| matches!(r, Response::WorkingDiff { .. }));
        match seen.last() {
            Some(Response::WorkingDiff { diff: Some(dd), staged: false, .. }) => {
                assert_eq!(dd.diff.hunks.len(), 1);
                let hl = dd.highlight.as_ref().expect("rust is highlighted");
                assert_eq!(hl.len(), 1);
                assert_eq!(hl[0].len(), dd.diff.hunks[0].lines.len());
            }
            other => panic!("{other:?}"),
        }
        w.send(Request::LoadCommit { id: "HEAD".into() });
        let seen = wait_for(&w, |r| matches!(r, Response::Commit { .. }));
        assert!(matches!(seen.last(), Some(Response::Commit { files, .. }) if files.len() == 1));
    }

    #[test]
    fn loads_comparison() {
        let (d, r) = repo();
        git(d.path(), &["checkout", "-q", "-b", "feature"]);
        std::fs::write(d.path().join("f.rs"), "fn f() {}\n").unwrap();
        git(d.path(), &["add", "."]);
        git(d.path(), &["commit", "-q", "-m", "feature work"]);
        git(d.path(), &["checkout", "-q", "main"]);
        let w = Worker::spawn(r, Options::default(), Arc::new(|| {}));
        w.send(Request::LoadCompare { base: "HEAD".into(), other: "feature".into() });
        let seen = wait_for(&w, |r| matches!(r, Response::Compare(_) | Response::Error(_)));
        match seen.last() {
            Some(Response::Compare(c)) => {
                assert_eq!(c.other, "feature");
                assert_eq!(c.ahead.len(), 1);
                assert_eq!(c.behind_count, 0);
                assert_eq!(c.files.len(), 1);
                assert!(c.files[0].highlight.is_some(), "rust is highlighted");
            }
            other => panic!("{other:?}"),
        }
        w.send(Request::LoadCompare { base: "HEAD".into(), other: "nope".into() });
        let seen = wait_for(&w, |r| matches!(r, Response::Compare(_) | Response::Error(_)));
        assert!(matches!(seen.last(), Some(Response::Error(_))));
    }

    #[cfg(unix)]
    #[test]
    fn launches_diff_tool_and_reports_failures() {
        let (d, mut r) = repo();
        let empty = d.path().join(".git/empty-global");
        std::fs::write(&empty, "").unwrap();
        r.set_env("GIT_CONFIG_GLOBAL", empty.to_string_lossy().into_owned());
        r.set_env("GIT_CONFIG_NOSYSTEM", "1");
        let out = d.path().join(".git/tool.out");
        git(d.path(), &["config", "difftool.fake.cmd", &format!("cat \"$REMOTE\" > '{}'", out.display())]);
        git(d.path(), &["config", "difftool.broken.cmd", "exit 3"]);
        std::fs::write(d.path().join("a.rs"), "changed\n").unwrap();
        let w = Worker::spawn(r, Options::default(), Arc::new(|| {}));

        let launch = |tool: Option<&str>| Request::LaunchDiffTool {
            target: DiffTarget::Unstaged,
            path: "a.rs".into(),
            tool: tool.map(String::from),
        };
        // No tool anywhere: an error, immediately.
        w.send(launch(None));
        let seen = wait_for(&w, |r| matches!(r, Response::Error(_)));
        assert!(matches!(seen.last(), Some(Response::Error(e)) if e.contains("No diff tool configured")));

        // The tool runs in the background and the worker stays responsive.
        w.send(launch(Some("fake")));
        w.send(Request::Refresh);
        wait_for(&w, |r| matches!(r, Response::Log(_)));
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::fs::read_to_string(&out).ok().as_deref() != Some("changed\n") {
            assert!(std::time::Instant::now() < deadline, "tool never ran");
            std::thread::sleep(Duration::from_millis(20));
        }

        // A tool that fails after launching is reported too.
        w.send(launch(Some("broken")));
        let seen = wait_for(&w, |r| matches!(r, Response::Error(_)));
        assert!(matches!(seen.last(), Some(Response::Error(e)) if e.contains("difftool")), "{seen:?}");
    }

    #[test]
    fn notify_is_called() {
        let (_d, r) = repo();
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c = count.clone();
        let w = Worker::spawn(
            r,
            Options::default(),
            Arc::new(move || {
                c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }),
        );
        w.send(Request::Refresh);
        wait_for(&w, |r| matches!(r, Response::Log(_)));
        assert!(count.load(std::sync::atomic::Ordering::SeqCst) >= 2);
    }
}
