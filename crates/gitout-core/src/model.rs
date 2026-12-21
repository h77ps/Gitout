//! Plain data types shared between the core and the UI.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::graph::GraphRow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub message: String,
    pub author_name: String,
    pub author_email: String,
    /// Seconds since the Unix epoch.
    pub author_time: i64,
    /// Offset from UTC in minutes.
    pub author_offset: i32,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_time: i64,
    pub parents: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefKind {
    LocalBranch,
    RemoteBranch,
    Tag,
    /// Detached HEAD marker.
    Head,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefLabel {
    pub name: String,
    pub kind: RefKind,
    /// True for the branch HEAD points at (or the detached HEAD label).
    pub is_head: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LogData {
    /// Newest first, topological order.
    pub commits: Vec<CommitInfo>,
    /// One row per commit, same order.
    pub graph: Vec<GraphRow>,
    /// Commit id -> labels.
    pub labels: HashMap<String, Vec<RefLabel>>,
    /// More commits exist beyond the limit.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HeadInfo {
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub detached: bool,
    pub unborn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchInfo {
    /// Short name: `main` or `origin/main`.
    pub name: String,
    pub full_ref: String,
    pub is_head: bool,
    /// Short upstream name like `origin/main`.
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub target: String,
    pub summary: String,
    /// When the branch was last checked out, left or moved (seconds since the Unix epoch, from the
    /// reflogs), or its newest commit's date when no reflog says; 0 for remote branches.
    pub last_used: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
    pub branches: Vec<BranchInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagInfo {
    pub name: String,
    /// Peeled commit id.
    pub target: String,
    pub annotated: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashEntry {
    pub index: usize,
    pub message: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub path: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub is_main: bool,
    pub is_current: bool,
    pub bare: bool,
    pub detached: bool,
    pub locked: Option<String>,
    pub prunable: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChange,
    Untracked,
    Conflicted,
}

impl ChangeKind {
    pub fn letter(self) -> &'static str {
        match self {
            ChangeKind::Added => "A",
            ChangeKind::Modified => "M",
            ChangeKind::Deleted => "D",
            ChangeKind::Renamed => "R",
            ChangeKind::Copied => "C",
            ChangeKind::TypeChange => "T",
            ChangeKind::Untracked => "?",
            ChangeKind::Conflicted => "!",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictEntry {
    pub path: String,
    /// Which sides have an entry in the index (ancestor, ours, theirs).
    pub ancestor: bool,
    pub ours: bool,
    pub theirs: bool,
}

impl ConflictEntry {
    pub fn describe(&self) -> &'static str {
        match (self.ours, self.theirs) {
            (true, true) if self.ancestor => "both modified",
            (true, true) => "both added",
            (true, false) => "deleted by them",
            (false, true) => "deleted by us",
            (false, false) => "both deleted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkingStatus {
    pub staged: Vec<StatusEntry>,
    pub unstaged: Vec<StatusEntry>,
    pub conflicted: Vec<ConflictEntry>,
}

impl WorkingStatus {
    pub fn is_clean(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty() && self.conflicted.is_empty()
    }

    /// True if tracked files have modifications (untracked files ignored).
    pub fn has_tracked_changes(&self) -> bool {
        !self.staged.is_empty()
            || !self.conflicted.is_empty()
            || self.unstaged.iter().any(|e| e.kind != ChangeKind::Untracked)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    /// Content without the trailing newline.
    pub content: String,
    /// The line is the last in its file and has no trailing newline.
    pub no_newline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub header: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

/// What an external diff tool should show for a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffTarget {
    /// Index vs working tree.
    Unstaged,
    /// HEAD vs index.
    Staged,
    /// A commit vs its first parent.
    Commit(String),
    /// Between two revisions.
    Range { from: String, to: String },
}

/// The two sides of a file for the diff tool; `None` where the file does not exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersions {
    pub path: String,
    pub old: Option<String>,
    pub new: Option<String>,
    pub old_label: String,
    pub new_label: String,
}

/// The three index stages of a conflicted file; `None` where a side has no version (deleted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictVersions {
    pub path: String,
    pub base: Option<String>,
    pub ours: Option<String>,
    pub theirs: Option<String>,
    /// Readable names for the two sides, e.g. the branch names.
    pub ours_label: String,
    pub theirs_label: String,
}

/// How `other` relates to `base` (see [`crate::Repo::compare`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    pub base: String,
    pub other: String,
    /// `None` when the histories are unrelated.
    pub merge_base: Option<String>,
    /// Commits in `other` but not in `base`, newest first (capped at [`crate::MAX_COMPARE_COMMITS`]).
    pub ahead: Vec<CommitInfo>,
    /// Commits in `base` but not in `other`, newest first (capped likewise).
    pub behind: Vec<CommitInfo>,
    /// Uncapped counts.
    pub ahead_count: usize,
    pub behind_count: usize,
    /// What `other` changes since the merge base (three-dot diff), or the
    /// plain tree diff `base`→`other` for unrelated histories.
    pub files: Vec<FileDiff>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    /// New path (or old path for deletions).
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    pub binary: bool,
    pub hunks: Vec<Hunk>,
    /// Hunks were omitted because the diff was too large.
    pub truncated: bool,
}

impl FileDiff {
    pub fn added_removed(&self) -> (usize, usize) {
        let mut a = 0;
        let mut r = 0;
        for l in self.hunks.iter().flat_map(|h| &h.lines) {
            match l.kind {
                LineKind::Added => a += 1,
                LineKind::Removed => r += 1,
                LineKind::Context => {}
            }
        }
        (a, r)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoState {
    Clean,
    Merging,
    Rebasing { interactive: bool },
    CherryPicking,
    Reverting,
    Bisecting,
    ApplyMailbox,
}

impl RepoState {
    pub fn describe(self) -> &'static str {
        match self {
            RepoState::Clean => "clean",
            RepoState::Merging => "Merge in progress",
            RepoState::Rebasing { interactive: true } => "Interactive rebase in progress",
            RepoState::Rebasing { interactive: false } => "Rebase in progress",
            RepoState::CherryPicking => "Cherry-pick in progress",
            RepoState::Reverting => "Revert in progress",
            RepoState::Bisecting => "Bisect in progress",
            RepoState::ApplyMailbox => "git am in progress",
        }
    }

    pub fn can_skip(self) -> bool {
        matches!(
            self,
            RepoState::Rebasing { .. } | RepoState::CherryPicking | RepoState::Reverting | RepoState::ApplyMailbox
        )
    }
}

/// Everything the UI needs besides history and diffs.
#[derive(Debug, Clone)]
pub struct RepoSnapshot {
    pub workdir: PathBuf,
    pub head: HeadInfo,
    pub state: RepoState,
    pub status: WorkingStatus,
    pub branches: Vec<BranchInfo>,
    pub remotes: Vec<RemoteInfo>,
    pub tags: Vec<TagInfo>,
    pub stashes: Vec<StashEntry>,
    pub worktrees: Vec<WorktreeInfo>,
    pub submodules: Vec<SubmoduleInfo>,
    /// Text of the change-group rules file (`GROUP_RULES_FILE`) in the worktree, if there is one.
    pub group_rules: Option<String>,
}

/// The file, at the worktree root, that holds rules for grouping changes by path.
pub const GROUP_RULES_FILE: &str = ".gitout-groups";

/// How a submodule's checkout compares with what the project records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmoduleState {
    /// Not cloned yet (`git submodule update --init` fetches it).
    Uninitialized,
    /// Checked out at the recorded commit, no local changes.
    UpToDate,
    /// Checked out at a different commit than the project records.
    OutOfDate,
    /// Has uncommitted changes inside it.
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmoduleInfo {
    pub name: String,
    /// Relative to the project's working tree, with `/`.
    pub path: String,
    pub url: Option<String>,
    /// The commit the project records for it.
    pub recorded: Option<String>,
    /// The commit checked out in it.
    pub head: Option<String>,
    pub state: SubmoduleState,
}

// ---------- operation parameters ----------

/// Whether a push may replace commits on the remote branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PushForce {
    #[default]
    No,
    /// `--force-with-lease`: refused if the remote branch moved since the last fetch.
    WithLease,
    /// `--force`: replaces whatever the remote branch has.
    Force,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MergeMode {
    #[default]
    Default,
    NoFastForward,
    FastForwardOnly,
    Squash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ResetMode {
    Soft,
    #[default]
    Mixed,
    Hard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictSide {
    Ours,
    Theirs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeKind {
    NewBranch { name: String, start: Option<String> },
    Existing { branch: String },
    Detached { commit: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TodoAction {
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

impl TodoAction {
    pub const ALL: [TodoAction; 6] = [
        TodoAction::Pick,
        TodoAction::Reword,
        TodoAction::Edit,
        TodoAction::Squash,
        TodoAction::Fixup,
        TodoAction::Drop,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TodoAction::Pick => "pick",
            TodoAction::Reword => "reword",
            TodoAction::Edit => "edit",
            TodoAction::Squash => "squash",
            TodoAction::Fixup => "fixup",
            TodoAction::Drop => "drop",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoItem {
    pub action: TodoAction,
    pub commit: String,
    pub summary: String,
    /// New message for reword/squash; `None` keeps git's default.
    pub message: Option<String>,
}

/// One move of a ref, from its reflog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflogEntry {
    /// Where the ref pointed after the move.
    pub id: String,
    /// What moved it, as git wrote it ("commit: Fix", "checkout: moving from a to b").
    pub message: String,
    /// Seconds since the Unix epoch.
    pub time: i64,
    /// Summary of the commit at `id`.
    pub summary: String,
    /// The commit is still in the repository (not pruned).
    pub exists: bool,
}

/// The newest commit, which can be uncommitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncommitPlan {
    pub commit: String,
    pub parent: String,
    pub summary: String,
    /// The full message, to put back in the commit box.
    pub message: String,
    /// Remote branches that already have the commit (pushing afterwards needs force).
    pub pushed_to: Vec<String>,
}

/// A run of commits on the current branch that can be squashed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquashPlan {
    /// The oldest selected commit (its author goes on the squashed commit).
    pub oldest: String,
    /// The newest selected commit (its files are the squashed commit's).
    pub newest: String,
    /// What the squashed commit sits on; `None` when the oldest is a root commit.
    pub parent: Option<String>,
    /// The newest selected commit is the branch tip, so nothing needs replaying.
    pub at_head: bool,
    /// Remote branches that already have some of the commits (pushing afterwards needs force).
    pub pushed_to: Vec<String>,
}
