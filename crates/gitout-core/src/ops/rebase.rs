use std::fmt::Write;

use crate::cli::shell_quote_path;
use crate::error::{Error, Result};
use crate::helper::{SEQUENCE_EDITOR_FLAG, TODO_ENV};
use crate::model::{TodoAction, TodoItem};
use crate::repo::Repo;

/// Builds git's todo file. Rewording (and custom squash messages) is done
/// with `exec git commit --amend -F <file>` lines so no editor is needed.
/// `write_msg(index, message)` stores a message and returns its file path.
pub(crate) fn build_todo(
    todo: &[TodoItem],
    mut write_msg: impl FnMut(usize, &str) -> Result<std::path::PathBuf>,
) -> Result<String> {
    let mut out = String::new();
    let mut have_commit = false;
    for (i, item) in todo.iter().enumerate() {
        let custom_msg = item.message.as_deref().filter(|m| !m.trim().is_empty());
        let line_action = match item.action {
            TodoAction::Drop => {
                let _ = writeln!(out, "drop {}", item.commit);
                continue;
            }
            TodoAction::Squash | TodoAction::Fixup if !have_commit => {
                return Err(Error::other(format!(
                    "cannot {} '{}': there is no previous commit",
                    item.action.as_str(),
                    item.summary
                )));
            }
            TodoAction::Reword => "pick",
            a => a.as_str(),
        };
        let _ = writeln!(out, "{line_action} {}", item.commit);
        have_commit = true;
        let amend_msg = match item.action {
            TodoAction::Reword | TodoAction::Squash | TodoAction::Fixup => custom_msg,
            _ => None,
        };
        if let Some(msg) = amend_msg {
            let path = write_msg(i, msg)?;
            let _ = writeln!(
                out,
                "exec git commit --amend --allow-empty --no-verify --quiet -F {}",
                shell_quote_path(&path)
            );
        }
    }
    if !have_commit {
        // git aborts on an all-drop todo with "nothing to do"; use noop to drop everything.
        out.push_str("noop\n");
    }
    Ok(out)
}

impl Repo {
    /// Commits that an interactive rebase onto `base` would rewrite, oldest
    /// first. `None` means from the root commit.
    pub fn rebase_todo(&self, base: Option<&str>) -> Result<Vec<TodoItem>> {
        let range = match base {
            Some(b) => format!("{b}..HEAD"),
            None => "HEAD".to_string(),
        };
        let out = self.cli().run(&["rev-list", "--reverse", "--topo-order", "--no-merges", &range])?;
        let repo = self.git2()?;
        out.stdout
            .lines()
            .filter(|l| !l.is_empty())
            .map(|id| {
                let c = repo.find_commit(git2::Oid::from_str(id)?)?;
                Ok(TodoItem {
                    action: TodoAction::Pick,
                    commit: id.to_string(),
                    summary: c.summary_bytes().map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default(),
                    message: None,
                })
            })
            .collect()
    }

    pub(crate) fn interactive_rebase(&self, base: Option<&str>, todo: &[TodoItem], autostash: bool) -> Result<String> {
        let helper =
            self.helper_exe().ok_or_else(|| Error::other("interactive rebase needs the gitout helper executable"))?;
        let dir = self.gitdir().join("gitout");
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        let text = build_todo(todo, |i, msg| {
            let p = dir.join(format!("msg-{i}.txt"));
            std::fs::write(&p, msg)?;
            Ok(p)
        })?;
        let todo_path = dir.join("todo");
        std::fs::write(&todo_path, text)?;

        let editor = format!("{} {}", shell_quote_path(helper), SEQUENCE_EDITOR_FLAG);
        let cli = self
            .cli()
            .with_env(&[("GIT_SEQUENCE_EDITOR", editor), (TODO_ENV, todo_path.to_string_lossy().into_owned())]);
        let mut args = vec!["rebase", "-i", if autostash { "--autostash" } else { "--no-autostash" }];
        match base {
            Some(b) => args.push(b),
            None => args.push("--root"),
        }
        Ok(cli.run(&args)?.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(action: TodoAction, c: &str, msg: Option<&str>) -> TodoItem {
        TodoItem { action, commit: c.into(), summary: c.into(), message: msg.map(str::to_string) }
    }

    #[test]
    fn builds_lines_and_exec_for_reword() {
        let todo = vec![
            item(TodoAction::Reword, "aaa", Some("new msg")),
            item(TodoAction::Squash, "bbb", None),
            item(TodoAction::Drop, "ccc", None),
            item(TodoAction::Fixup, "ddd", Some("combined")),
            item(TodoAction::Edit, "eee", None),
        ];
        let text = build_todo(&todo, |i, _| Ok(format!("/m/{i}").into())).unwrap();
        assert_eq!(
            text,
            "pick aaa\n\
             exec git commit --amend --allow-empty --no-verify --quiet -F '/m/0'\n\
             squash bbb\n\
             drop ccc\n\
             fixup ddd\n\
             exec git commit --amend --allow-empty --no-verify --quiet -F '/m/3'\n\
             edit eee\n"
        );
    }

    #[test]
    fn reword_without_message_is_plain_pick() {
        let text = build_todo(&[item(TodoAction::Reword, "a", None)], |_, _| unreachable!()).unwrap();
        assert_eq!(text, "pick a\n");
    }

    #[test]
    fn squash_first_is_rejected() {
        assert!(build_todo(&[item(TodoAction::Squash, "a", None)], |_, _| unreachable!()).is_err());
        assert!(
            build_todo(&[item(TodoAction::Drop, "a", None), item(TodoAction::Fixup, "b", None)], |_, _| unreachable!())
                .is_err()
        );
    }

    #[test]
    fn all_dropped_uses_noop() {
        let text = build_todo(&[item(TodoAction::Drop, "a", None)], |_, _| unreachable!()).unwrap();
        assert_eq!(text, "drop a\nnoop\n");
    }
}
