//! State of one open repository and the glue between views and the worker.

use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use gitout_core::model::{CommitInfo, DiffTarget, LogData, PushForce, RepoSnapshot};
use gitout_core::{CommandRecord, Op, Repo};

use crate::dialogs::Dialog;
use crate::merge_state::MergeState;
use crate::settings::Settings;
use crate::views::rebase::RebaseEditor;
use crate::watcher::RepoWatcher;
use crate::worker::{CompareData, DiffData, FileToolData, MergeToolData, Request, Response, Worker};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Changes,
    History,
    Compare,
    /// The built-in side-by-side diff tool.
    DiffTool,
    /// The built-in three-way merge tool.
    Merge,
    /// Terminals running a shell in the repository's folder.
    Terminal,
}

/// Something a view asked for; processed after drawing.
#[derive(Debug, Clone)]
pub enum Action {
    Run(Op),
    Dialog(Dialog),
    /// Checkout that first checks for local changes.
    Checkout(String),
    SelectCommit(String),
    SelectChange {
        path: String,
        staged: bool,
    },
    ShowView(View),
    /// Compare a ref with HEAD.
    Compare(String),
    /// Open a file in the built-in diff tool.
    DiffTool {
        target: DiffTarget,
        path: String,
    },
    /// Open a file in the external diff tool.
    ExternalDiffTool {
        target: DiffTarget,
        path: String,
    },
    /// Load the diff tool's file again (after an option changed).
    ReloadDiffTool,
    CloseDiffTool,
    /// Resolve a conflicted file in the built-in merge tool.
    MergeTool(String),
    CloseMergeTool,
    /// Resolve a conflicted file in the external merge tool.
    ExternalMergeTool(String),
    /// Close the comparison and return to history.
    CloseCompare,
    StartInteractiveRebase {
        base: Option<String>,
    },
    Copy(String),
    Refresh,
    /// Load more history.
    LoadMore,
    /// Ask whether these commits (oldest first) can be squashed.
    CheckSquash(Vec<String>),
    /// Undo the newest commit, keeping its changes staged: checks first, then asks.
    Uncommit(String),
    /// Open the HEAD history window.
    ShowReflog,
    /// Undo (or redo) the newest journal entry; `id`, when given, must be that entry.
    Undo {
        redo: bool,
        id: Option<u64>,
    },
    /// Scroll the history table to the selected commit.
    ScrollToSelected,
    /// Open a path (e.g. a worktree) in a new tab.
    OpenRepo(PathBuf),
    /// Open the working folder in the configured editor.
    OpenInEditor,
    /// Open a file or folder (relative to the working folder) in the configured editor.
    OpenFileInEditor(String),
    /// Change the change groups (applied by the app, which owns the settings).
    EditGroups(crate::change_groups::GroupEdit),
    /// Write the change-group rules file and reload.
    SaveGroupRules(String),
    /// A click on a file in Changes with groups on: Ctrl toggles it, Shift picks a range.
    PickFile {
        path: String,
        ctrl: bool,
        shift: bool,
    },
    /// Pick exactly these files (empty: none).
    SetFilePicks(Vec<String>),
    /// Show a change group's tab (the commit button then commits that group), or "Changes" (`None`).
    ShowGroup(Option<String>),
    /// While History shows one history: show this branch's (a full ref, like `refs/heads/feature`), or
    /// HEAD's (`None`).
    FollowBranch(Option<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub kind: ToastKind,
    pub text: String,
    /// Full text for the error details window, when `text` is a summary.
    pub details: Option<String>,
    /// An Undo button: the repository tab's path and the undo entry it reverses.
    pub undo: Option<(PathBuf, u64)>,
}

impl Toast {
    pub fn error(t: impl Into<String>) -> Self {
        Toast { kind: ToastKind::Error, text: t.into(), details: None, undo: None }
    }
    pub fn info(t: impl Into<String>) -> Self {
        Toast { kind: ToastKind::Info, text: t.into(), details: None, undo: None }
    }
    pub fn success(t: impl Into<String>) -> Self {
        Toast { kind: ToastKind::Success, text: t.into(), details: None, undo: None }
    }
}

pub struct CommitDetail {
    pub info: CommitInfo,
    pub files: Vec<DiffData>,
    pub selected_file: usize,
}

/// A loaded conflict in the merge tool.
pub struct MergeTool {
    pub data: Box<MergeToolData>,
    pub state: MergeState,
    /// The chunk last navigated to.
    pub current: Option<usize>,
    /// A chunk to scroll to on the next frame.
    pub scroll_to: Option<usize>,
    /// Scroll offset of the result column, from the last frame.
    pub offset: egui::Vec2,
    /// A scroll offset to apply on the next frame (wheel over a side column).
    pub set_offset: Option<egui::Vec2>,
    /// Asking before closing with unsaved changes / saving with conflicts left.
    pub confirm_close: bool,
    /// The file to open instead once the unsaved result may be discarded (with `confirm_close`).
    pub switch_to: Option<String>,
    pub confirm_resolve: bool,
    /// Highlighting of the result, keyed by a hash of its text.
    pub result_highlight: Option<(u64, Option<Vec<Vec<crate::highlight::Span>>>)>,
}

/// The conflicted file shown in [`View::Merge`].
/// The commits checked for squashing (oldest first), and the answer: the remote branches that
/// already have them, or why they can't be squashed.
pub type SquashCheck = (Vec<String>, Result<Vec<String>, String>);

pub struct MergeToolState {
    pub path: String,
    /// `None` while loading.
    pub tool: Option<Result<MergeTool, String>>,
    pub back: View,
    /// Offer the external merge tool (not when Gitout is itself git's merge tool).
    pub external: bool,
    /// Conflicted files the merge tool can open (both sides changed), to pick from; kept up to date
    /// from the repository's status. Empty when Gitout runs as git's merge tool.
    pub conflicts: Vec<String>,
}

impl MergeToolState {
    pub fn new(path: String, back: View) -> Self {
        MergeToolState { path, tool: None, back, external: true, conflicts: Vec::new() }
    }

    pub fn accept(&mut self, data: Result<Box<MergeToolData>, String>) {
        self.tool = Some(data.map(|data| {
            let state = MergeState::new(data.merge.clone());
            let first = state.step(None, true, true).or_else(|| state.step(None, true, false));
            MergeTool {
                data,
                state,
                current: first,
                scroll_to: first,
                offset: egui::Vec2::ZERO,
                set_offset: None,
                confirm_close: false,
                switch_to: None,
                confirm_resolve: false,
                result_highlight: None,
            }
        }));
    }
}

/// The file shown in [`View::DiffTool`].
pub struct DiffToolState {
    pub target: DiffTarget,
    pub path: String,
    pub ignore_whitespace: bool,
    /// `None` while loading.
    pub data: Option<Result<Box<FileToolData>, String>>,
    /// The change last jumped to.
    pub current: Option<usize>,
    /// A row to scroll to on the next frame.
    pub scroll_to: Option<usize>,
    /// First visible row, from the last frame.
    pub top_row: usize,
    pub h_offset: f32,
    /// Wrap long lines instead of scrolling sideways.
    pub wrap: bool,
    /// The view to return to on close.
    pub back: View,
    /// Offer the external diff tool (not when Gitout is itself git's diff tool).
    pub external: bool,
}

impl DiffToolState {
    pub fn new(target: DiffTarget, path: String, back: View) -> Self {
        DiffToolState {
            target,
            path,
            ignore_whitespace: false,
            data: None,
            current: None,
            scroll_to: None,
            top_row: 0,
            h_offset: 0.0,
            wrap: false,
            back,
            external: true,
        }
    }

    pub fn request(&self) -> Request {
        Request::LoadFileVersions {
            target: self.target.clone(),
            path: self.path.clone(),
            ignore_whitespace: self.ignore_whitespace,
        }
    }

    /// Takes loaded data; on first load, jumps to the first change.
    pub fn accept(&mut self, data: Result<Box<FileToolData>, String>) {
        let first_load = self.data.is_none();
        if let Ok(d) = &data {
            if first_load && !d.rows.changes.is_empty() {
                self.current = Some(0);
                self.scroll_to = Some(d.rows.changes[0].start);
            } else if self.current.is_some_and(|c| c >= d.rows.changes.len()) {
                self.current = d.rows.changes.len().checked_sub(1);
            }
        }
        self.data = Some(data);
    }

    /// Moves to the next (`forward`) or previous change, relative to the current change or,
    /// when the user has scrolled elsewhere, to what is on screen.
    pub fn step(&mut self, forward: bool) {
        let Some(Ok(d)) = &self.data else { return };
        let changes = &d.rows.changes;
        if changes.is_empty() {
            return;
        }
        let on_screen = |c: usize| changes[c].start >= self.top_row && changes[c].start < self.top_row + 40;
        let next = match self.current.filter(|c| on_screen(*c) || self.scroll_to.is_some()) {
            Some(c) if forward => (c + 1 < changes.len()).then_some(c + 1),
            Some(c) => c.checked_sub(1),
            None if forward => changes.iter().position(|r| r.start > self.top_row),
            None => changes.iter().rposition(|r| r.start < self.top_row),
        };
        if let Some(n) = next {
            self.current = Some(n);
            self.scroll_to = Some(changes[n].start);
        }
    }
}

/// The comparison shown in [`View::Compare`].
pub struct CompareState {
    /// The ref being compared with HEAD.
    pub other: String,
    /// `None` while loading.
    pub data: Option<CompareData>,
    pub selected_file: usize,
}

impl CompareState {
    pub fn new(other: String) -> Self {
        CompareState { other, data: None, selected_file: 0 }
    }

    /// Takes a result if it is for this comparison, keeping the selected
    /// file selected when it is still in the list.
    pub fn accept(&mut self, d: CompareData) -> bool {
        if d.other != self.other {
            return false;
        }
        let prev = self.data.as_ref().and_then(|old| old.files.get(self.selected_file)).map(|f| f.diff.path.clone());
        self.selected_file = prev.and_then(|p| d.files.iter().position(|f| f.diff.path == p)).unwrap_or(0);
        self.data = Some(d);
        true
    }
}

pub struct SelectedChange {
    pub path: String,
    pub staged: bool,
}

pub const MAX_LOG_ENTRIES: usize = 500;

pub struct RepoTab {
    pub path: PathBuf,
    pub name: String,
    worker: Worker,
    _watcher: Option<RepoWatcher>,

    pub snapshot: Option<RepoSnapshot>,
    pub log: Option<LogData>,
    pub view: View,
    /// The last view shown other than the terminal, where Ctrl+` goes back to.
    pub view_before_terminal: View,

    pub selected_commit: Option<String>,
    pub commit_detail: Option<CommitDetail>,
    pub compare: Option<CompareState>,
    pub diff_tool: Option<DiffToolState>,
    pub merge_tool: Option<MergeToolState>,
    /// This repository's terminal tabs (kept while other modes are shown).
    pub terminals: crate::views::terminal::Terminals,
    /// Commits marked with Ctrl/Shift+click in history (for cherry-picking several).
    pub picked: BTreeSet<String>,
    pub scroll_to_selected: bool,
    pub history_filter: String,
    /// Whether the commits picked in history (oldest first) can be squashed, with the remote
    /// branches that already have them; `Err` says why not.
    pub squash_check: Option<SquashCheck>,
    /// What undo and redo would do next (from the worker's journal).
    pub undo_state: crate::worker::UndoState,
    /// The HEAD history window is open, and what it shows.
    pub show_reflog: bool,
    pub reflog: Option<Vec<gitout_core::model::ReflogEntry>>,

    pub selected_change: Option<SelectedChange>,
    pub working_diff: Option<DiffData>,
    pub line_selection: BTreeSet<(usize, usize)>,
    pub commit_msg: String,
    pub amend: bool,
    pub signoff: bool,

    pub sidebar_filter: String,
    /// Some sidebar section was open last frame (the button offers Collapse all, else Expand all).
    pub sidebar_any_open: bool,
    /// Collapse all was clicked: close the remotes inside Remotes once it is drawn again.
    pub sidebar_collapse_nested: bool,
    /// Branches picked in the sidebar with Ctrl/Shift+click.
    pub branch_picks: crate::views::sidebar::BranchPicks,
    /// Files picked in Changes with Ctrl/Shift+click (with change groups on), to group together.
    pub file_picks: crate::views::sidebar::BranchPicks,
    /// The Changes files in the order shown, for Shift+click ranges.
    pub change_order: Vec<String>,
    /// The change group whose tab is shown (the commit button commits it); `None`: "Changes".
    pub group_tab: Option<String>,
    /// The branch whose history History shows while it shows one history (a full ref); `None`: HEAD's.
    pub history_branch: Option<String>,
    pub log_limit: usize,
    pub busy: Option<String>,
    pub progress: Option<String>,
    pub command_log: VecDeque<CommandRecord>,
    pub dialog: Option<Dialog>,
    pub rebase_editor: Option<RebaseEditor>,
    pub toasts: Vec<Toast>,
    /// Paths to open as new tabs (bubbled to the app).
    pub open_requests: Vec<PathBuf>,
}

impl RepoTab {
    pub fn open(path: PathBuf, settings: &Settings, ctx: &egui::Context) -> Result<RepoTab, String> {
        let mut repo = Repo::open(&path).map_err(|e| {
            log::warn!("cannot open {}: {e}", path.display());
            e.to_string()
        })?;
        log::info!("opened {}", path.display());
        repo.set_helper_exe(std::env::current_exe().ok());
        if let Ok(exe) = std::env::current_exe() {
            crate::askpass::configure(&mut repo, &exe);
        }
        let workdir = repo.workdir().to_path_buf();
        let name = repo.name();
        let c = ctx.clone();
        let worker = Worker::spawn(repo, settings.worker_options(), Arc::new(move || c.request_repaint()));
        worker.send(Request::Refresh);
        let watcher_tx = worker.sender();
        let watcher = RepoWatcher::start(&workdir, move || {
            let _ = watcher_tx.send(Request::Refresh);
        });
        Ok(RepoTab {
            path: workdir,
            name,
            worker,
            _watcher: watcher,
            snapshot: None,
            log: None,
            view: View::Changes,
            view_before_terminal: View::Changes,
            selected_commit: None,
            commit_detail: None,
            compare: None,
            diff_tool: None,
            merge_tool: None,
            terminals: Default::default(),
            picked: BTreeSet::new(),
            scroll_to_selected: false,
            history_filter: String::new(),
            squash_check: None,
            undo_state: Default::default(),
            show_reflog: false,
            reflog: None,
            selected_change: None,
            working_diff: None,
            line_selection: BTreeSet::new(),
            commit_msg: String::new(),
            amend: false,
            signoff: false,
            sidebar_filter: String::new(),
            sidebar_any_open: true,
            sidebar_collapse_nested: false,
            branch_picks: Default::default(),
            file_picks: Default::default(),
            change_order: Vec::new(),
            group_tab: None,
            history_branch: None,
            log_limit: settings.log_limit,
            busy: None,
            progress: None,
            command_log: VecDeque::new(),
            dialog: None,
            rebase_editor: None,
            toasts: Vec::new(),
            open_requests: Vec::new(),
        })
    }

    pub fn send(&self, req: Request) {
        self.worker.send(req);
    }

    pub fn current_branch(&self) -> Option<&str> {
        self.snapshot.as_ref().and_then(|s| s.head.branch.as_deref())
    }

    /// Drains worker responses and updates state.
    pub fn poll(&mut self) {
        let responses: Vec<Response> = self.worker.try_iter().collect();
        for r in responses {
            self.handle(r);
        }
    }

    fn handle(&mut self, r: Response) {
        match r {
            Response::Snapshot(s) => {
                self.snapshot = Some(*s);
                self.revalidate_selected_change();
                // a branch checked out is HEAD, and a branch deleted has no history: back to HEAD's
                if let (Some(b), Some(s)) = (&self.history_branch, &self.snapshot)
                    && !following_makes_sense(s, b)
                {
                    self.history_branch = None;
                    self.send(Request::FollowBranch(None));
                }
                if self.show_reflog {
                    self.send(Request::LoadReflog);
                }
                // the working tree or index may have changed under the diff tool
                if let Some(d) = &self.diff_tool
                    && matches!(d.target, DiffTarget::Unstaged | DiffTarget::Staged)
                {
                    self.send(d.request());
                }
            }
            Response::Log(l) => {
                if let Some(sel) = &self.selected_commit
                    && !l.commits.iter().any(|c| &c.id == sel)
                    && !self.is_stash(sel)
                {
                    self.selected_commit = None;
                    self.commit_detail = None;
                }
                self.log = Some(*l);
                // the branch may have moved or been pushed: check the picked commits again
                if self.picked.len() > 1
                    && let Some(log) = &self.log
                {
                    let ids: Vec<String> = log.commits.iter().map(|c| c.id.clone()).collect();
                    let commits = crate::util::oldest_first(&ids, &self.picked);
                    if commits.len() > 1 {
                        self.send(Request::CheckSquash { commits });
                    }
                }
                // A refresh may have moved HEAD or the compared ref.
                self.reload_compare();
            }
            Response::SquashCheck { commits, result } => self.squash_check = Some((commits, result)),
            Response::UncommitCheck(Ok(plan)) => {
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog::Uncommit {
                        commit: plan.commit,
                        summary: plan.summary,
                        pushed_to: plan.pushed_to,
                    });
                }
            }
            Response::UncommitCheck(Err(e)) => self.toasts.push(Toast::error(format!("Can't uncommit: {e}"))),
            Response::Compare(d) => {
                if let Some(c) = self.compare.as_mut() {
                    c.accept(*d);
                }
            }
            Response::Commit { info, files } => {
                if self.selected_commit.as_deref() == Some(info.id.as_str()) {
                    let keep = self.commit_detail.as_ref().filter(|d| d.info.id == info.id).map(|d| d.selected_file);
                    self.commit_detail = Some(CommitDetail {
                        selected_file: keep.unwrap_or(0).min(files.len().saturating_sub(1)),
                        info: *info,
                        files,
                    });
                }
            }
            Response::MergeTool { path, data } => {
                if let Some(m) = self.merge_tool.as_mut().filter(|m| m.path == path && m.tool.is_none()) {
                    m.accept(data);
                }
            }
            Response::FileTool { target, path, data } => {
                if let Some(d) = self.diff_tool.as_mut().filter(|d| d.target == target && d.path == path) {
                    d.accept(data);
                }
            }
            Response::WorkingDiff { path, staged, diff } => {
                if self.selected_change.as_ref().is_some_and(|s| s.path == path && s.staged == staged) {
                    self.working_diff = diff;
                    self.line_selection.clear();
                }
            }
            Response::RebaseTodo { base, items } => {
                if items.is_empty() {
                    self.toasts.push(Toast::error("No commits to rebase"));
                } else {
                    self.rebase_editor = Some(RebaseEditor::new(base, items));
                }
            }
            Response::OpStarted(label) => {
                self.busy = Some(label);
                self.progress = None;
            }
            Response::Progress(p) => self.progress = Some(p),
            Response::UndoState(state) => self.undo_state = state,
            Response::Reflog(log) => self.reflog = Some(log),
            Response::UndoCheck(Ok((entry, plan))) => {
                if !plan.touches_files && plan.pushed_to.is_empty() {
                    // only refs move, and redo brings them back: no need to ask
                    self.send(Request::Run(Op::Undo { entry }));
                } else if self.dialog.is_none() {
                    self.dialog = Some(Dialog::Undo { entry, plan });
                }
            }
            Response::UndoCheck(Err(e)) => self.toasts.push(Toast::error(e)),
            Response::OpFinished { op, result, recorded } => {
                self.busy = None;
                self.progress = None;
                let toasts_before = self.toasts.len();
                match result {
                    Ok(_) => {
                        if let Op::SaveMergeResult { path, mark_resolved: true, .. } = &op
                            && self.merge_tool.as_ref().is_some_and(|m| &m.path == path)
                        {
                            self.toasts.push(Toast::success(format!("Resolved {path}")));
                            if let Some(m) = self.merge_tool.take() {
                                self.view = m.back;
                            }
                        }
                        if let Op::AddWorktree { path, .. } = &op {
                            // git takes a relative path from the working folder
                            self.open_requests.push(self.workdir().join(path));
                        }
                        if let Op::Squash { commits, .. } = &op {
                            self.toasts.push(Toast::success(format!("Squashed {} commits into one", commits.len())));
                            self.picked.clear();
                            self.squash_check = None;
                        }
                        if let Op::Commit { only, .. } = &op {
                            self.commit_msg.clear();
                            self.amend = false;
                            if !only.is_empty() {
                                self.file_picks.picked.clear();
                            }
                        }
                        if let Op::Uncommit { commit } = &op {
                            let message = self.commit_message(commit);
                            self.toasts.push(Toast::success(uncommitted_toast(commit, message.as_deref())));
                            if let Some(m) = message
                                && self.commit_msg.trim().is_empty()
                            {
                                self.commit_msg = m;
                            }
                            self.amend = false;
                        }
                        if let Op::Undo { entry } = &op {
                            let what = if entry.redo { "Redone" } else { "Undone" };
                            self.toasts.push(Toast::success(format!("{what}: {}", entry.label)));
                        } else if (op.is_network()
                            || recorded.is_some()
                            || matches!(op, Op::Commit { .. } | Op::Merge { .. } | Op::Rebase { .. }))
                            && self.toasts.len() == toasts_before
                        {
                            self.toasts.push(Toast::success(format!("{} — done", op.label())));
                        }
                    }
                    Err(e) => match force_push_offer(&op, &e) {
                        Some(d) if self.dialog.is_none() => self.dialog = Some(d),
                        _ => self.toasts.push(op_failed_toast(&op.label(), &e)),
                    },
                }
                // also on a failure that changed something (some of several branches deleted)
                if let Some(id) = recorded
                    && self.toasts.len() > toasts_before
                    && let Some(t) = self.toasts.last_mut()
                {
                    t.undo = Some((self.path.clone(), id));
                }
            }
            Response::Command(rec) => {
                self.command_log.push_back(rec);
                while self.command_log.len() > MAX_LOG_ENTRIES {
                    self.command_log.pop_front();
                }
            }
            Response::Error(e) => {
                log::warn!("{}: {e}", self.name);
                self.toasts.push(Toast::error(e));
            }
        }
    }

    fn reload_compare(&self) {
        if let Some(c) = &self.compare {
            self.send(Request::LoadCompare { base: "HEAD".into(), other: c.other.clone() });
        }
    }

    fn is_stash(&self, id: &str) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.stashes.iter().any(|st| st.id == id))
    }

    /// After a refresh, keep the selected file selected (moving between
    /// staged/unstaged if needed) and reload its diff.
    fn revalidate_selected_change(&mut self) {
        let Some(snap) = &self.snapshot else { return };
        let Some(sel) = &self.selected_change else { return };
        let in_unstaged = snap.status.unstaged.iter().any(|e| e.path == sel.path)
            || snap.status.conflicted.iter().any(|e| e.path == sel.path);
        let in_staged = snap.status.staged.iter().any(|e| e.path == sel.path);
        let staged = match (sel.staged, in_unstaged, in_staged) {
            (true, _, true) => Some(true),
            (false, true, _) => Some(false),
            (_, true, false) => Some(false),
            (_, false, true) => Some(true),
            _ => None,
        };
        match staged {
            Some(staged) => {
                let path = sel.path.clone();
                self.selected_change = Some(SelectedChange { path: path.clone(), staged });
                self.send(Request::LoadWorkingDiff { path, staged });
            }
            None => {
                self.selected_change = None;
                self.working_diff = None;
            }
        }
    }

    /// Processes view actions. Returns actions the app must handle.
    pub fn apply(&mut self, actions: Vec<Action>, ctx: &egui::Context, settings: &Settings) {
        for a in actions {
            match a {
                Action::Run(op) => self.send(Request::Run(op)),
                Action::DiffTool { target, path } => {
                    let back = if self.view == View::DiffTool {
                        self.diff_tool.as_ref().map(|d| d.back).unwrap_or(View::Changes)
                    } else {
                        self.view
                    };
                    let mut state = DiffToolState::new(target, path, back);
                    state.wrap = settings.diff_wrap;
                    self.send(state.request());
                    self.diff_tool = Some(state);
                    self.view = View::DiffTool;
                }
                Action::ReloadDiffTool => {
                    if let Some(d) = &self.diff_tool {
                        self.send(d.request());
                    }
                }
                Action::CloseDiffTool => {
                    if let Some(d) = self.diff_tool.take() {
                        self.view = d.back;
                    }
                }
                Action::ExternalDiffTool { target, path } => {
                    self.send(Request::LaunchDiffTool {
                        target,
                        path,
                        tool: crate::settings::tool(&settings.diff_tool),
                    });
                }
                Action::MergeTool(path) => {
                    let back = match self.view {
                        View::Merge => self.merge_tool.as_ref().map(|m| m.back).unwrap_or(View::Changes),
                        v => v,
                    };
                    self.send(Request::LoadConflict { path: path.clone() });
                    self.merge_tool = Some(MergeToolState::new(path, back));
                    self.view = View::Merge;
                }
                Action::CloseMergeTool => {
                    if let Some(m) = self.merge_tool.take() {
                        self.view = m.back;
                    }
                }
                Action::ExternalMergeTool(path) => {
                    self.send(Request::Run(Op::MergeTool { path, tool: crate::settings::tool(&settings.merge_tool) }));
                }
                Action::Dialog(d) => self.dialog = Some(d),
                Action::Checkout(target) => {
                    let dirty = self.snapshot.as_ref().is_some_and(|s| s.status.has_tracked_changes());
                    if dirty {
                        self.dialog = Some(Dialog::CheckoutDirty { target });
                    } else {
                        self.send(Request::Run(Op::Checkout { target }));
                    }
                }
                Action::SelectCommit(id) => {
                    if self.selected_commit.as_deref() != Some(id.as_str()) {
                        self.selected_commit = Some(id.clone());
                        self.commit_detail = None;
                        self.send(Request::LoadCommit { id });
                    }
                }
                Action::SelectChange { path, staged } => {
                    self.selected_change = Some(SelectedChange { path: path.clone(), staged });
                    self.working_diff = None;
                    self.line_selection.clear();
                    self.send(Request::LoadWorkingDiff { path, staged });
                }
                Action::ShowView(v) => self.view = v,
                Action::Compare(other) => {
                    self.compare = Some(CompareState::new(other));
                    self.view = View::Compare;
                    self.reload_compare();
                }
                Action::CloseCompare => {
                    self.compare = None;
                    if self.view == View::Compare {
                        self.view = View::History;
                    }
                }
                Action::StartInteractiveRebase { base } => self.send(Request::LoadRebaseTodo { base }),
                Action::Copy(text) => {
                    ctx.copy_text(text);
                    self.toasts.push(Toast::info("Copied to clipboard"));
                }
                Action::Refresh => {
                    let mut o = settings.worker_options();
                    o.log_limit = self.log_limit;
                    self.send(Request::SetOptions(o));
                    self.send(Request::Refresh);
                }
                Action::Uncommit(commit) => self.send(Request::CheckUncommit { commit }),
                Action::Undo { redo, id } => self.send(Request::CheckUndo { redo, id }),
                Action::ShowReflog => {
                    self.show_reflog = true;
                    self.send(Request::LoadReflog);
                }
                Action::CheckSquash(commits) => {
                    if commits.len() > 1 {
                        self.send(Request::CheckSquash { commits });
                    }
                }
                Action::LoadMore => {
                    self.log_limit += settings.log_limit.max(1000);
                    let mut o = settings.worker_options();
                    o.log_limit = self.log_limit;
                    self.send(Request::SetOptions(o));
                }
                Action::ScrollToSelected => self.scroll_to_selected = true,
                Action::OpenRepo(p) => self.open_requests.push(p),
                Action::OpenInEditor => self.open_in_editor(&settings.editor),
                Action::OpenFileInEditor(p) => self.open_file_in_editor(&settings.editor, &p),
                // applied by the app before the tab sees the actions
                Action::EditGroups(_) => {}
                Action::SaveGroupRules(text) => self.save_group_rules(&text),
                Action::PickFile { path, ctrl, shift } => {
                    let picks = &mut self.file_picks;
                    crate::views::sidebar::pick_click(
                        &mut picks.picked,
                        &mut picks.anchor,
                        &self.change_order,
                        "",
                        &path,
                        ctrl,
                        shift,
                    );
                }
                Action::SetFilePicks(paths) => {
                    self.file_picks.anchor = paths.first().cloned();
                    self.file_picks.picked = paths.into_iter().collect();
                }
                Action::FollowBranch(branch) => {
                    if branch != self.history_branch {
                        self.history_branch = branch.clone();
                        self.send(Request::FollowBranch(branch));
                    }
                }
                Action::ShowGroup(group) => {
                    if group != self.group_tab {
                        self.file_picks.picked.clear();
                    }
                    self.group_tab = group;
                }
            }
        }
    }

    /// The worktree's folder.
    pub fn workdir(&self) -> PathBuf {
        self.snapshot.as_ref().map(|s| s.workdir.clone()).unwrap_or_else(|| self.path.clone())
    }

    /// Writes the change-group rules file at the worktree root (an empty text removes it).
    fn save_group_rules(&mut self, text: &str) {
        use crate::change_groups::{RulesSave, rules_save};
        let file = self.workdir().join(gitout_core::model::GROUP_RULES_FILE);
        let result = match rules_save(file.exists(), text) {
            RulesSave::Nothing => return,
            RulesSave::Delete => match std::fs::remove_file(&file) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            },
            RulesSave::Write => {
                let mut text = text.to_string();
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                std::fs::write(&file, text)
            }
        };
        match result {
            Ok(()) => {
                self.toasts.push(Toast::info(format!("Saved {}", gitout_core::model::GROUP_RULES_FILE)));
                self.send(Request::Refresh);
            }
            Err(e) => self.toasts.push(Toast {
                kind: ToastKind::Error,
                text: format!("Could not save {}: {e}", file.display()),
                details: None,
                undo: None,
            }),
        }
    }

    /// Opens this tab's working folder in the editor `setting` names (or the default).
    pub fn open_in_editor(&mut self, setting: &str) {
        let dir = self.workdir();
        self.launch_editor(setting, &dir, &dir);
    }

    /// Opens `path` (relative to the working folder) in the editor `setting` names, from the
    /// working folder.
    pub fn open_file_in_editor(&mut self, setting: &str, path: &str) {
        let dir = self.workdir();
        let full = dir.join(path);
        if !full.exists() {
            self.toasts.push(Toast::error(format!("{path} is not in the working folder (it was deleted or moved)")));
            return;
        }
        self.launch_editor(setting, &full, &dir);
    }

    fn launch_editor(&mut self, setting: &str, path: &std::path::Path, dir: &std::path::Path) {
        let cmd = crate::editor::command(setting);
        match crate::editor::launch(cmd, path, dir) {
            Ok(()) => self.toasts.push(Toast::info(format!("Opening in {}", crate::editor::display_name(cmd)))),
            Err(e) => self.toasts.push(Toast {
                kind: ToastKind::Error,
                text: format!("Could not open the editor: {e}"),
                details: Some(format!(
                    "Command: {cmd}\n{e}\n\nSet the editor command in View → Settings → Editor and tools. Use a full path if the \
                     program is not on PATH, and {{path}} to choose where the folder or file goes."
                )),
                undo: None,
            }),
        }
    }

    /// Message of the HEAD commit (for amend).
    pub fn head_message(&self) -> Option<String> {
        let head = self.snapshot.as_ref()?.head.commit.clone()?;
        self.commit_message(&head)
    }

    /// The message of a commit in the loaded history.
    fn commit_message(&self, id: &str) -> Option<String> {
        self.log.as_ref()?.commits.iter().find(|c| c.id == id).map(|c| c.message.trim_end().to_string())
    }
}

/// Toast after uncommitting: which commit, and where its changes and message went.
fn uncommitted_toast(commit: &str, message: Option<&str>) -> String {
    let short = &commit[..commit.len().min(7)];
    match message.and_then(|m| m.lines().next()) {
        Some(summary) => format!("Uncommitted {short} \"{summary}\": its changes are staged"),
        None => format!("Uncommitted {short}: its changes are staged"),
    }
}

/// Removes git's noisy prefixes from error text for display.
/// Error toast for a failed operation: a cleaned-up summary, with git's
/// complete output kept for the details window.
/// After git rejects a push, offers to push again with the force that would get through:
/// `--force-with-lease` when the branch was rewritten (as after a rebase or amend) over commits
/// already fetched, plain `--force` when the remote has commits never fetched or the lease refused.
/// Both ask first, saying what would be lost.
pub fn force_push_offer(op: &Op, err: &str) -> Option<Dialog> {
    let Op::Push { remote, branch, set_upstream, force } = op else { return None };
    let reason = err.lines().find(|l| l.contains("[rejected]"))?;
    let has = |why: &str| reason.contains(&format!("({why})"));
    let target = format!("{remote}/{branch}");
    let (next, message) = match force {
        PushForce::No if has("non-fast-forward") => (
            PushForce::WithLease,
            format!(
                "{target} has commits that {branch} no longer has, as happens after a rebase or amend.\n\n\
                 Force push with lease replaces them with your branch. It is refused if someone pushed to \
                 {target} since your last fetch, so no work you have not seen is lost.\n\n\
                 If those commits should be kept, cancel and pull instead."
            ),
        ),
        PushForce::No if has("fetch first") => (
            PushForce::Force,
            format!(
                "{target} has commits you have not fetched, probably pushed by someone else.\n\n\
                 Usually you should cancel and pull, to combine their work with yours.\n\n\
                 Force push overwrites {target} with your branch, and their commits are lost from it."
            ),
        ),
        PushForce::WithLease if has("stale info") => (
            PushForce::Force,
            format!(
                "The force push with lease was refused: {target} changed since your last fetch, so it has \
                 commits you have not seen.\n\n\
                 Usually you should cancel and fetch, to look at them first.\n\n\
                 Force push overwrites {target} with your branch, and those commits are lost from it."
            ),
        ),
        _ => return None,
    };
    Some(Dialog::Confirm {
        title: "Push rejected".into(),
        message,
        op: Op::Push { remote: remote.clone(), branch: branch.clone(), set_upstream: *set_upstream, force: next },
        danger: true,
    })
}

pub fn op_failed_toast(label: &str, err: &str) -> Toast {
    Toast {
        kind: ToastKind::Error,
        text: format!("{label} failed:\n{}", clean_error(err)),
        details: Some(format!("{label} failed:\n\n{}", err.trim_end())),
        undo: None,
    }
}

pub fn clean_error(e: &str) -> String {
    let lines: Vec<&str> = e.lines().map(str::trim_end).filter(|l| !l.is_empty() && !l.starts_with("hint:")).collect();
    let mut s = lines.join("\n");
    if s.chars().count() > 600 {
        s = s.chars().take(600).collect::<String>() + "…";
    }
    s
}

/// Whether History can follow `branch` (a full ref) rather than HEAD: it exists and is not HEAD.
fn following_makes_sense(snap: &gitout_core::model::RepoSnapshot, branch: &str) -> bool {
    let mut all = snap.branches.iter().chain(snap.remotes.iter().flat_map(|r| &r.branches));
    all.any(|b| b.full_ref == branch && !b.is_head)
}

/// The branch name to show for a full ref: `feature`, `origin/feature`.
pub fn branch_name(full_ref: &str) -> &str {
    full_ref.strip_prefix("refs/heads/").or_else(|| full_ref.strip_prefix("refs/remotes/")).unwrap_or(full_ref)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Polls until the snapshot's rules file is `want`.
    fn wait_for_rules(tab: &mut RepoTab, want: Option<&str>) {
        let start = std::time::Instant::now();
        while tab.snapshot.as_ref().map(|s| s.group_rules.as_deref()) != Some(want) {
            assert!(start.elapsed().as_secs() < 20, "rules still {:?}", tab.snapshot.as_ref().map(|s| &s.group_rules));
            std::thread::sleep(std::time::Duration::from_millis(20));
            tab.poll();
        }
    }

    /// Polls until the log's newest commit is `subject`.
    fn wait_for_log(tab: &mut RepoTab, subject: &str) {
        let start = std::time::Instant::now();
        while tab.log.as_ref().and_then(|l| l.commits.first()).map(|c| c.summary.as_str()) != Some(subject) {
            let now = tab.log.as_ref().and_then(|l| l.commits.first()).map(|c| c.summary.clone());
            assert!(start.elapsed().as_secs() < 20, "log starts at {now:?}, not {subject}");
            std::thread::sleep(std::time::Duration::from_millis(20));
            tab.poll();
        }
    }

    #[test]
    fn history_follows_the_branch_picked_and_goes_back_to_head() {
        let dir = tempfile::TempDir::new().unwrap();
        let ctx = egui::Context::default();
        let mut tab = crate::views::repo::tests::tab_on_repo(dir.path(), &ctx);
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["checkout", "-q", "-b", "feature"]);
        std::fs::write(dir.path().join("f.txt"), "f\n").unwrap();
        git(&["add", "f.txt"]);
        git(&["commit", "-q", "-m", "on feature"]);
        git(&["checkout", "-q", "main"]);
        let settings = Settings::default();
        let go = |tab: &mut RepoTab, a: Action| tab.apply(vec![a], &ctx, &settings);
        go(&mut tab, Action::Refresh);
        wait_for_log(&mut tab, "a");

        go(&mut tab, Action::FollowBranch(Some("refs/heads/feature".into())));
        assert_eq!(tab.history_branch.as_deref(), Some("refs/heads/feature"));
        wait_for_log(&mut tab, "on feature");
        assert!(!tab.log.as_ref().unwrap().commits.iter().any(|c| c.summary == "b"), "only feature's history");

        go(&mut tab, Action::FollowBranch(None));
        wait_for_log(&mut tab, "a");

        // checking out the branch followed: it is HEAD now, so History follows HEAD again
        go(&mut tab, Action::FollowBranch(Some("refs/heads/feature".into())));
        git(&["checkout", "-q", "feature"]);
        go(&mut tab, Action::Refresh);
        wait_for_log(&mut tab, "on feature");
        let start = std::time::Instant::now();
        while tab.history_branch.is_some() {
            assert!(start.elapsed().as_secs() < 20, "still following {:?}", tab.history_branch);
            std::thread::sleep(std::time::Duration::from_millis(20));
            tab.poll();
        }

        // a followed branch that is deleted: back to HEAD
        git(&["checkout", "-q", "main"]);
        go(&mut tab, Action::FollowBranch(Some("refs/heads/feature".into())));
        wait_for_log(&mut tab, "on feature");
        git(&["branch", "-q", "-D", "feature"]);
        go(&mut tab, Action::Refresh);
        wait_for_log(&mut tab, "a");
        assert_eq!(tab.history_branch, None);
    }

    #[cfg(unix)]
    #[test]
    fn open_in_editor_gets_the_files_full_path() {
        let dir = tempfile::TempDir::new().unwrap();
        let ctx = egui::Context::default();
        let mut tab = crate::views::repo::tests::tab_on_repo(dir.path(), &ctx);
        let out = tempfile::TempDir::new().unwrap();
        let out = out.path().join("opened");
        let settings =
            Settings { editor: format!("sh -c 'echo \"$0\" > \"{}\"'", out.display()), ..Settings::default() };
        tab.apply(vec![Action::OpenFileInEditor("a.txt".into())], &ctx, &settings);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !std::fs::read_to_string(&out).is_ok_and(|s| s.ends_with('\n')) {
            assert!(std::time::Instant::now() < deadline, "the editor did not start");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let got = std::fs::read_to_string(&out).unwrap();
        let canon = |p: &str| std::path::Path::new(p).canonicalize().unwrap();
        assert_eq!(canon(got.trim_end()), canon(&dir.path().join("a.txt").to_string_lossy()));
        assert_eq!(
            tab.toasts.last().map(|t| t.kind),
            Some(ToastKind::Info),
            "{:?}",
            tab.toasts.last().map(|t| &t.text)
        );

        // a deleted file cannot be opened: say so, and start nothing
        std::fs::remove_file(&out).unwrap();
        tab.apply(vec![Action::OpenFileInEditor("gone.txt".into())], &ctx, &settings);
        let last = tab.toasts.last().unwrap();
        assert_eq!(last.kind, ToastKind::Error);
        assert!(last.text.contains("gone.txt"), "{}", last.text);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!out.exists());
    }

    #[test]
    fn a_new_worktree_is_opened_once_it_is_made() {
        use gitout_core::model::WorktreeKind;
        let dir = tempfile::TempDir::new().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        let ctx = egui::Context::default();
        let mut tab = crate::views::repo::tests::tab_on_repo(&repo, &ctx);
        let settings = Settings::default();
        // a path relative to the repository, as git takes it
        let op = Op::AddWorktree {
            path: "../repo-wt".into(),
            kind: WorktreeKind::NewBranch { name: "wt".into(), start: None },
        };
        tab.apply(vec![Action::Run(op)], &ctx, &settings);
        let start = std::time::Instant::now();
        while tab.open_requests.is_empty() {
            assert!(
                start.elapsed().as_secs() < 20,
                "not opened; toasts: {:?}",
                tab.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
            tab.poll();
        }
        let opened = tab.open_requests[0].canonicalize().unwrap();
        assert_eq!(opened, dir.path().join("repo-wt").canonicalize().unwrap());

        // a worktree that cannot be made is not opened
        tab.open_requests.clear();
        let op = Op::AddWorktree { path: "../repo-wt".into(), kind: WorktreeKind::Existing { branch: "wt".into() } };
        tab.apply(vec![Action::Run(op)], &ctx, &settings);
        let before = tab.toasts.len();
        let start = std::time::Instant::now();
        while tab.toasts.len() == before {
            assert!(start.elapsed().as_secs() < 20, "no error");
            std::thread::sleep(std::time::Duration::from_millis(20));
            tab.poll();
        }
        assert!(tab.open_requests.is_empty());
    }

    #[test]
    fn saving_the_rules_template_makes_a_file_with_no_groups() {
        use crate::change_groups::{RULES_EXAMPLE, WorktreeGroups, group, parse_rules};
        let dir = tempfile::TempDir::new().unwrap();
        let ctx = egui::Context::default();
        let mut tab = crate::views::repo::tests::tab_on_repo(dir.path(), &ctx);
        let file = dir.path().join(gitout_core::model::GROUP_RULES_FILE);
        assert!(!file.exists());

        tab.save_group_rules(RULES_EXAMPLE);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), RULES_EXAMPLE, "the template, as is");
        wait_for_rules(&mut tab, Some(RULES_EXAMPLE));
        let s = tab.snapshot.as_ref().unwrap();
        let g = group(&s.status, &parse_rules(RULES_EXAMPLE), &WorktreeGroups::default());
        assert!(
            g.groups.is_empty(),
            "no groups of its own: {:?}",
            g.groups.iter().map(|g| &g.name).collect::<Vec<_>>()
        );

        tab.save_group_rules("");
        assert!(!file.exists(), "emptied: the file goes");
        wait_for_rules(&mut tab, None);
    }

    #[test]
    fn uncommit_toast_names_the_commit() {
        assert_eq!(
            uncommitted_toast("0123456789", Some("Fix it\n\nbody")),
            "Uncommitted 0123456 \"Fix it\": its changes are staged"
        );
        assert_eq!(uncommitted_toast("0123456789", None), "Uncommitted 0123456: its changes are staged");
    }

    #[test]
    fn rejected_pushes_offer_the_force_that_would_work() {
        let push = |force| Op::Push { remote: "origin".into(), branch: "main".into(), set_upstream: false, force };
        let err = |why: &str| {
            format!(
                "git push failed: To /x/remote.git\n ! [rejected]        main -> main ({why})\nerror: failed to push some refs to '/x'\n"
            )
        };
        let offered = |op: &Op, e: &str| match force_push_offer(op, e) {
            Some(Dialog::Confirm { op: Op::Push { force, .. }, danger: true, .. }) => Some(force),
            None => None,
            other => panic!("{other:?}"),
        };
        // rewritten history the remote already showed us: the lease is enough
        assert_eq!(offered(&push(PushForce::No), &err("non-fast-forward")), Some(PushForce::WithLease));
        // commits we never fetched, or the lease refused: only plain force would push
        assert_eq!(offered(&push(PushForce::No), &err("fetch first")), Some(PushForce::Force));
        assert_eq!(offered(&push(PushForce::WithLease), &err("stale info")), Some(PushForce::Force));
        // nothing left to offer
        assert_eq!(offered(&push(PushForce::Force), &err("non-fast-forward")), None);
        assert_eq!(offered(&push(PushForce::WithLease), &err("non-fast-forward")), None);
        assert_eq!(offered(&push(PushForce::No), "could not read Username"), None);
        assert_eq!(offered(&Op::Fetch { remote: None, prune: false }, &err("non-fast-forward")), None);
    }

    fn tool_with(old: &str, new: &str) -> DiffToolState {
        let v = gitout_core::model::FileVersions {
            path: "f.txt".into(),
            old: Some(old.into()),
            new: Some(new.into()),
            old_label: "a".into(),
            new_label: "b".into(),
        };
        let mut st = DiffToolState::new(DiffTarget::Unstaged, "f.txt".into(), View::History);
        st.accept(Ok(Box::new(FileToolData::build(v, false, &Default::default()))));
        st
    }

    #[test]
    fn diff_tool_opens_on_the_first_change_and_steps_through_them() {
        // changes at rows 1, 3 and 60
        let old: String = (0..70).map(|i| format!("l{i}\n")).collect();
        let new = old.replace("l1\n", "X\n").replace("l3\n", "Y\n").replace("l60\n", "Z\n");
        let mut st = tool_with(&old, &new);
        assert_eq!((st.current, st.scroll_to), (Some(0), Some(1)));
        st.step(true);
        assert_eq!((st.current, st.scroll_to), (Some(1), Some(3)));
        st.step(true);
        st.step(true);
        assert_eq!((st.current, st.scroll_to), (Some(2), Some(60)), "stops at the last change");
        st.step(false);
        assert_eq!(st.current, Some(1));

        // after scrolling away from the current change, steps go from what is on screen
        st.scroll_to = None;
        st.top_row = 50;
        st.step(false);
        assert_eq!(st.current, Some(1), "previous change above row 50");
        st.scroll_to = None;
        st.top_row = 50;
        st.step(true);
        assert_eq!(st.current, Some(2), "next change below row 50");

        // a reload with fewer changes keeps the index in range and does not jump
        st.scroll_to = None;
        st.accept(Ok(Box::new(FileToolData::build(
            gitout_core::model::FileVersions {
                path: "f.txt".into(),
                old: Some("a\n".into()),
                new: Some("b\n".into()),
                old_label: String::new(),
                new_label: String::new(),
            },
            false,
            &Default::default(),
        ))));
        assert_eq!((st.current, st.scroll_to), (Some(0), None));
    }

    #[test]
    fn identical_files_have_nothing_to_step_to() {
        let mut st = tool_with("same\n", "same\n");
        assert_eq!(st.current, None);
        st.step(true);
        assert_eq!((st.current, st.scroll_to), (None, None));
    }

    fn cmp_data(other: &str, paths: &[&str]) -> CompareData {
        let file = |p: &str| {
            DiffData::new(
                gitout_core::model::FileDiff {
                    path: p.into(),
                    old_path: None,
                    kind: gitout_core::model::ChangeKind::Modified,
                    binary: false,
                    hunks: vec![],
                    truncated: false,
                },
                None,
            )
        };
        CompareData {
            base: "HEAD".into(),
            other: other.into(),
            merge_base: None,
            ahead: vec![],
            behind: vec![],
            ahead_count: 0,
            behind_count: 0,
            files: paths.iter().map(|p| file(p)).collect(),
        }
    }

    #[test]
    fn compare_state_ignores_results_for_another_target() {
        let mut c = CompareState::new("feature".into());
        assert!(!c.accept(cmp_data("other", &["a"])));
        assert!(c.data.is_none());
        assert!(c.accept(cmp_data("feature", &["a"])));
        assert_eq!(c.data.as_ref().unwrap().files.len(), 1);
    }

    #[test]
    fn compare_state_keeps_selected_file_across_reloads() {
        let mut c = CompareState::new("feature".into());
        c.accept(cmp_data("feature", &["a", "b", "c"]));
        c.selected_file = 2; // "c"
        c.accept(cmp_data("feature", &["b", "c"]));
        assert_eq!(c.selected_file, 1, "still on \"c\"");
        c.accept(cmp_data("feature", &["x"]));
        assert_eq!(c.selected_file, 0, "file gone: back to the first");
    }

    #[test]
    fn clean_error_strips_hints_and_blank_lines() {
        let e = "git merge failed: CONFLICT\n\nhint: do this\nhint: or that\nAutomatic merge failed";
        assert_eq!(clean_error(e), "git merge failed: CONFLICT\nAutomatic merge failed");
    }

    #[test]
    fn failed_op_toast_keeps_full_output_as_details() {
        let long = format!("fatal: boom\nhint: try this\n{}", "x".repeat(1000));
        let t = op_failed_toast("Merge feature", &long);
        assert_eq!(t.kind, ToastKind::Error);
        assert!(t.text.starts_with("Merge feature failed:\nfatal: boom"));
        assert!(t.text.chars().count() < 700, "toast text stays short");
        let d = t.details.expect("details");
        assert!(d.contains("hint: try this"), "details keep hints");
        assert!(d.ends_with(&"x".repeat(1000)), "details are not truncated");
    }

    #[test]
    fn clean_error_truncates() {
        let e = "x".repeat(1000);
        assert_eq!(clean_error(&e).chars().count(), 601);
    }
}
