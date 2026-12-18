mod compare;
mod diff;
mod log;
mod reflog;
mod refs;
mod squash;
mod status;
mod submodule;
mod uncommit;
mod versions;
mod worktree;

pub use compare::MAX_COMPARE_COMMITS;
pub(crate) use log::commit_info_from;
pub use versions::MAX_TOOL_FILE_BYTES;

/// Lossy UTF-8 conversion for names and messages from libgit2.
pub(crate) fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}
