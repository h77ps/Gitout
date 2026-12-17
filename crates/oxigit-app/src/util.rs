//! Small pure helpers used by the views.

use oxigit_core::model::CommitInfo;

/// "3 minutes ago"-style relative time, given `now` and `then` in Unix seconds.
pub fn relative_time(now: i64, then: i64) -> String {
    let d = (now - then).max(0);
    let (n, unit) = match d {
        0..=59 => return "just now".into(),
        60..=3599 => (d / 60, "minute"),
        3600..=86_399 => (d / 3600, "hour"),
        86_400..=2_591_999 => (d / 86_400, "day"),
        2_592_000..=31_535_999 => (d / 2_592_000, "month"),
        _ => (d / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// `YYYY-MM-DD HH:MM` in the commit's own timezone.
pub fn absolute_time(secs: i64, offset_minutes: i32) -> String {
    let t = secs + offset_minutes as i64 * 60;
    let days = t.div_euclid(86_400);
    let rem = t.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let sign = if offset_minutes < 0 { '-' } else { '+' };
    let off = offset_minutes.abs();
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} {sign}{:02}{:02}", rem / 3600, rem % 3600 / 60, off / 60, off % 60)
}

/// Days since 1970-01-01 to (year, month, day). Howard Hinnant's algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Case-insensitive match of a history search query against a commit.
pub fn commit_matches(c: &CommitInfo, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    c.id.starts_with(&q)
        || c.message.to_lowercase().contains(&q)
        || c.author_name.to_lowercase().contains(&q)
        || c.author_email.to_lowercase().contains(&q)
}

/// Case-insensitive substring filter for sidebar items.
pub fn name_matches(name: &str, filter: &str) -> bool {
    filter.is_empty() || name.to_lowercase().contains(&filter.to_lowercase())
}

/// Default local branch name for checking out a remote branch (`origin/feat/x` -> `feat/x`).
pub fn local_name_for_remote(remote_branch: &str, remotes: &[String]) -> String {
    remotes
        .iter()
        .filter_map(|r| remote_branch.strip_prefix(&format!("{r}/")))
        .min_by_key(|s| s.len())
        .unwrap_or(remote_branch)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_times() {
        assert_eq!(relative_time(100, 100), "just now");
        assert_eq!(relative_time(160, 100), "1 minute ago");
        assert_eq!(relative_time(100 + 7200, 100), "2 hours ago");
        assert_eq!(relative_time(100 + 86_400 * 3, 100), "3 days ago");
        assert_eq!(relative_time(100 + 86_400 * 65, 100), "2 months ago");
        assert_eq!(relative_time(100 + 86_400 * 800, 100), "2 years ago");
        assert_eq!(relative_time(0, 100), "just now");
    }

    #[test]
    fn absolute_times() {
        assert_eq!(absolute_time(0, 0), "1970-01-01 00:00 +0000");
        // 2024-02-29 12:34:00 UTC
        assert_eq!(absolute_time(1_709_210_040, 0), "2024-02-29 12:34 +0000");
        assert_eq!(absolute_time(1_709_210_040, 120), "2024-02-29 14:34 +0200");
        assert_eq!(absolute_time(1_709_210_040, -330), "2024-02-29 07:04 -0530");
    }

    fn commit() -> CommitInfo {
        CommitInfo {
            id: "abcdef1234".into(),
            short_id: "abcdef1".into(),
            summary: "Fix Parser".into(),
            message: "Fix Parser\n\nDetails".into(),
            author_name: "Jane Doe".into(),
            author_email: "jane@example.com".into(),
            author_time: 0,
            author_offset: 0,
            committer_name: String::new(),
            committer_email: String::new(),
            committer_time: 0,
            parents: vec![],
        }
    }

    #[test]
    fn commit_search() {
        let c = commit();
        assert!(commit_matches(&c, ""));
        assert!(commit_matches(&c, "parser"));
        assert!(commit_matches(&c, "details"));
        assert!(commit_matches(&c, "jane"));
        assert!(commit_matches(&c, "ABCD"));
        assert!(!commit_matches(&c, "bcd"));
        assert!(!commit_matches(&c, "nothing"));
    }

    #[test]
    fn remote_local_names() {
        let remotes = vec!["origin".to_string(), "up/stream".to_string()];
        assert_eq!(local_name_for_remote("origin/main", &remotes), "main");
        assert_eq!(local_name_for_remote("origin/feat/x", &remotes), "feat/x");
        assert_eq!(local_name_for_remote("up/stream/dev", &remotes), "dev");
        assert_eq!(local_name_for_remote("other/x", &remotes), "other/x");
    }

    #[test]
    fn sidebar_filter() {
        assert!(name_matches("Feature/X", "feat"));
        assert!(name_matches("abc", ""));
        assert!(!name_matches("abc", "z"));
    }
}
