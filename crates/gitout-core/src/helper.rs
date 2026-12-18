//! Helper modes run by git as a child process of Gitout.
//!
//! Git is given `GIT_SEQUENCE_EDITOR="<exe> --sequence-editor"`; git appends
//! the path of its todo file, and this helper overwrites it with the todo list
//! prepared by Gitout (path in [`TODO_ENV`]).

use std::path::Path;

pub const SEQUENCE_EDITOR_FLAG: &str = "--sequence-editor";
pub const TODO_ENV: &str = "GITOUT_TODO_FILE";

/// Handles helper-mode arguments. Returns `Some(exit_code)` if `args`
/// (including program name) requested a helper mode.
pub fn run_helper(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(SEQUENCE_EDITOR_FLAG) {
        return None;
    }
    let Some(target) = args.get(2) else {
        eprintln!("gitout: missing todo file argument");
        return Some(2);
    };
    let Ok(src) = std::env::var(TODO_ENV) else {
        eprintln!("gitout: {TODO_ENV} not set");
        return Some(2);
    };
    match std::fs::copy(Path::new(&src), Path::new(target)) {
        Ok(_) => Some(0),
        Err(e) => {
            eprintln!("gitout: cannot write todo file: {e}");
            Some(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_other_args() {
        assert_eq!(run_helper(&["x".into()]), None);
        assert_eq!(run_helper(&["x".into(), "--other".into()]), None);
    }

    #[test]
    fn missing_target_is_error() {
        assert_eq!(run_helper(&["x".into(), SEQUENCE_EDITOR_FLAG.into()]), Some(2));
    }
}
