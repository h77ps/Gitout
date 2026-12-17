mod diff;
mod log;
mod refs;
mod status;
mod worktree;

pub(crate) use log::commit_info_from;

/// Lossy UTF-8 conversion for names and messages from libgit2.
pub(crate) fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}
