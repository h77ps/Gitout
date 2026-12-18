//! Squashing a run of commits into one, without an interactive rebase.

use crate::error::{Error, Result};
use crate::repo::Repo;

impl Repo {
    /// Makes one commit with the newest selected commit's files, the oldest one's author and
    /// `message`, on the oldest one's parent. If the run ends at the branch tip the branch just
    /// moves to it (index and working tree untouched); otherwise the newer commits are replayed on
    /// top, which cannot conflict because the files are the same (uncommitted work is stashed and
    /// restored around it).
    pub(crate) fn squash(&self, commits: &[String], message: &str) -> Result<String> {
        if message.trim().is_empty() {
            return Err(Error::other("The squashed commit needs a message."));
        }
        let plan = self.squash_check(commits).map_err(Error::other)?;
        let author = self.commit_info(&plan.oldest)?;
        let offset = author.author_offset;
        let date = format!(
            "{} {}{:02}{:02}",
            author.author_time,
            if offset < 0 { '-' } else { '+' },
            offset.abs() / 60,
            offset.abs() % 60
        );
        let cli = self.cli().with_env(&[
            ("GIT_AUTHOR_NAME", author.author_name.clone()),
            ("GIT_AUTHOR_EMAIL", author.author_email.clone()),
            ("GIT_AUTHOR_DATE", date),
        ]);
        let tree = format!("{}^{{tree}}", plan.newest);
        let mut args = vec!["commit-tree", tree.as_str()];
        if let Some(p) = &plan.parent {
            args.extend(["-p", p.as_str()]);
        }
        args.extend(["-F", "-"]);
        let mut message = message.trim_end().to_string();
        message.push('\n');
        let squashed = cli.run_with_stdin(&args, message.as_bytes())?.stdout.trim().to_string();
        let out = if plan.at_head {
            self.cli().run(&["reset", "--soft", &squashed])?
        } else {
            self.cli().run(&["rebase", "--autostash", "--onto", &squashed, &plan.newest])?
        };
        Ok(out.text())
    }
}
