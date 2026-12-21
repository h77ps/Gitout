//! Change groups: named buckets of working-copy files, committed one at a time.
//!
//! A file's group comes from, in order: a manual assignment (kept in settings, per worktree), the
//! first matching rule of a group whose Auto switch is on (rules come from the `.gitout-groups` file
//! at the worktree root), or nothing. So a file is in at most one group.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gitout_core::model::{GROUP_RULES_FILE, StatusEntry, WorkingStatus};
use serde::{Deserialize, Serialize};

use crate::settings::Settings;
use crate::tab::Action;

/// A change to a worktree's groups (they live in settings, so the app applies these).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupEdit {
    /// Put files in a group (made if new), or in no group.
    Assign {
        paths: Vec<String>,
        group: Option<String>,
    },
    /// Make an empty group.
    Add(String),
    Rename {
        old: String,
        new: String,
    },
    Delete(String),
    /// Switch a group's rules on or off.
    SetAuto {
        group: String,
        on: bool,
    },
    /// Put the groups (tabs) in this order.
    Reorder(Vec<String>),
}

/// Applies the `Action::EditGroups` in `actions` to the groups of the worktree at `workdir`, and
/// removes them from `actions`. Names given to groups are remembered for reuse.
pub fn apply_edits(actions: &mut Vec<Action>, settings: &mut Settings, workdir: &Path) {
    let mut rest = Vec::with_capacity(actions.len());
    for a in actions.drain(..) {
        let Action::EditGroups(edit) = a else {
            rest.push(a);
            continue;
        };
        let remember = match &edit {
            GroupEdit::Assign { group: Some(g), .. } | GroupEdit::Add(g) => Some(g.clone()),
            GroupEdit::Rename { new, .. } => Some(new.clone()),
            _ => None,
        };
        let ok = settings.edit_groups(workdir, |wt| match edit {
            GroupEdit::Assign { paths, group } => {
                wt.assign(&paths, group.as_deref());
                true
            }
            GroupEdit::Add(name) => {
                wt.add_group(&name);
                true
            }
            GroupEdit::Rename { old, new } => wt.rename(&old, &new),
            GroupEdit::Delete(name) => {
                wt.delete(&name);
                true
            }
            GroupEdit::SetAuto { group, on } => {
                wt.set_auto(&group, on);
                true
            }
            GroupEdit::Reorder(order) => {
                wt.groups = order;
                true
            }
        });
        if ok && let Some(name) = remember {
            settings.remember_group_name(&name);
        }
    }
    *actions = rest;
}

/// A group name as typed: trimmed, and `[`/`]` (which the rules file uses) refused.
pub fn valid_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        Err("Name is required".into())
    } else if name.contains(['[', ']']) || name.contains('\n') {
        Err("A group name cannot contain [ or ]".into())
    } else {
        Ok(name.to_string())
    }
}

/// A group's rules, as read from the rules file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleGroup {
    pub name: String,
    pub patterns: Vec<String>,
}

/// Reads the rules file: `[Name]` starts a group, each line under it is a path pattern, `#` starts
/// a comment line. A group named twice gets the patterns of both. Lines before any header are ignored.
pub fn parse_rules(text: &str) -> Vec<RuleGroup> {
    let mut groups: Vec<RuleGroup> = Vec::new();
    let mut current: Option<usize> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let name = name.trim();
            if name.is_empty() {
                current = None;
                continue;
            }
            current = Some(groups.iter().position(|g| g.name == name).unwrap_or_else(|| {
                groups.push(RuleGroup { name: name.to_string(), patterns: Vec::new() });
                groups.len() - 1
            }));
        } else if let Some(i) = current {
            groups[i].patterns.push(line.to_string());
        }
    }
    groups
}

/// Whether `pattern` matches the repo-relative `path`.
///
/// - With a wildcard (`*`, `?`) it is a glob. `*` and `?` stay within one folder; `**` spans
///   folders. A glob with no `/` is matched against the file name alone, so `*.css` matches
///   `web/app.css`.
/// - Without a wildcard it is a partial match: ending in `/` it matches that folder (`web/` matches
///   `web/a/b.ts`); otherwise any part of the path (`schema` matches `db/schema.sql`).
pub fn pattern_matches(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim().trim_start_matches('/');
    if pattern.is_empty() {
        return false;
    }
    if pattern.contains(['*', '?']) {
        let target = if pattern.contains('/') { path } else { path.rsplit('/').next().unwrap_or(path) };
        glob(pattern.as_bytes(), target.as_bytes())
    } else if pattern.ends_with('/') {
        path.starts_with(pattern)
    } else {
        path.contains(pattern)
    }
}

fn glob(p: &[u8], s: &[u8]) -> bool {
    match p {
        [] => s.is_empty(),
        [b'*', b'*', b'/', rest @ ..] => {
            // `**/` matches no folder or any number of them
            glob(rest, s) || s.iter().enumerate().any(|(i, &c)| c == b'/' && glob(rest, &s[i + 1..]))
        }
        [b'*', b'*', rest @ ..] => (0..=s.len()).any(|i| glob(rest, &s[i..])),
        [b'*', rest @ ..] => {
            let end = s.iter().position(|&c| c == b'/').unwrap_or(s.len());
            (0..=end).any(|i| glob(rest, &s[i..]))
        }
        [b'?', rest @ ..] => matches!(s, [c, tail @ ..] if *c != b'/' && glob(rest, tail)),
        [c, rest @ ..] => matches!(s, [d, tail @ ..] if d == c && glob(rest, tail)),
    }
}

/// One worktree's groups, as kept in settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorktreeGroups {
    /// Groups made in the app, in the order shown. They stay when empty, until deleted.
    pub groups: Vec<String>,
    /// Files placed by hand: `Some(group)`, or `None` for "in no group" even if a rule matches.
    pub files: BTreeMap<String, Option<String>>,
    /// Groups whose rules are switched off.
    pub auto_off: BTreeSet<String>,
}

impl WorktreeGroups {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.files.is_empty() && self.auto_off.is_empty()
    }

    /// The group `path` is in.
    pub fn group_of<'a>(&'a self, path: &str, rules: &'a [RuleGroup]) -> Option<&'a str> {
        if let Some(manual) = self.files.get(path) {
            return manual.as_deref();
        }
        rules
            .iter()
            .filter(|g| !self.auto_off.contains(&g.name))
            .find(|g| g.patterns.iter().any(|p| pattern_matches(p, path)))
            .map(|g| g.name.as_str())
    }

    /// Puts `paths` in `group` (made if new), or in no group.
    pub fn assign(&mut self, paths: &[String], group: Option<&str>) {
        if let Some(g) = group {
            self.add_group(g);
        }
        for p in paths {
            self.files.insert(p.clone(), group.map(str::to_string));
        }
    }

    pub fn add_group(&mut self, name: &str) {
        if !self.groups.iter().any(|g| g == name) {
            self.groups.push(name.to_string());
        }
    }

    /// Deletes a group made in the app: its files go back to what the rules say.
    pub fn delete(&mut self, name: &str) {
        self.groups.retain(|g| g != name);
        self.files.retain(|_, g| g.as_deref() != Some(name));
        self.auto_off.remove(name);
    }

    /// Renames a group; false if `new` is already a group here.
    pub fn rename(&mut self, old: &str, new: &str) -> bool {
        if old == new || self.groups.iter().any(|g| g == new) {
            return false;
        }
        for g in &mut self.groups {
            if g == old {
                *g = new.to_string();
            }
        }
        for g in self.files.values_mut().flatten() {
            if g == old {
                *g = new.to_string();
            }
        }
        if self.auto_off.remove(old) {
            self.auto_off.insert(new.to_string());
        }
        true
    }

    pub fn set_auto(&mut self, name: &str, on: bool) {
        if on {
            self.auto_off.remove(name);
        } else {
            self.auto_off.insert(name.to_string());
        }
    }

    /// Forgets files that no longer have changes, so they leave their group.
    pub fn prune(&mut self, status: &WorkingStatus) {
        let live: BTreeSet<&str> = status.staged.iter().chain(&status.unstaged).map(|e| e.path.as_str()).collect();
        self.files.retain(|p, _| live.contains(p.as_str()));
    }
}

/// A group and its files, ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    /// The rules file has patterns for it.
    pub has_rules: bool,
    /// Its rules are switched on.
    pub auto: bool,
    /// Made in the app (so it can be renamed or deleted here), not only in the rules file.
    pub manual: bool,
    pub unstaged: Vec<StatusEntry>,
    pub staged: Vec<StatusEntry>,
}

impl Group {
    /// How many files are in it (a file both staged and unstaged counts once).
    pub fn len(&self) -> usize {
        self.unstaged.iter().chain(&self.staged).map(|e| e.path.as_str()).collect::<BTreeSet<_>>().len()
    }

    pub fn is_empty(&self) -> bool {
        self.unstaged.is_empty() && self.staged.is_empty()
    }

    /// The paths to commit it with: its files, plus the old path of a staged rename.
    pub fn commit_paths(&self) -> Vec<String> {
        let mut set: BTreeSet<&str> = self.unstaged.iter().chain(&self.staged).map(|e| e.path.as_str()).collect();
        set.extend(self.staged.iter().filter_map(|e| e.old_path.as_deref()));
        set.into_iter().map(str::to_string).collect()
    }
}

/// The working copy split into groups.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grouped {
    pub groups: Vec<Group>,
    /// Files in no group.
    pub unstaged: Vec<StatusEntry>,
    pub staged: Vec<StatusEntry>,
}

impl Grouped {
    pub fn group(&self, name: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.name == name)
    }
}

/// Sorts the staged and unstaged files into groups. Conflicted files are never grouped (they are
/// shown on their own). Groups in settings come first, in their order (the tab order), then the other
/// groups of the rules file, in its order: every group is shown, with files or not.
pub fn group(status: &WorkingStatus, rules: &[RuleGroup], wt: &WorktreeGroups) -> Grouped {
    let mut groups: Vec<Group> = Vec::new();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    let mut ensure = |groups: &mut Vec<Group>, name: &str| -> usize {
        *index.entry(name.to_string()).or_insert_with(|| {
            let has_rules = rules.iter().any(|r| r.name == name && !r.patterns.is_empty());
            groups.push(Group {
                name: name.to_string(),
                has_rules,
                auto: !wt.auto_off.contains(name),
                manual: wt.groups.iter().any(|g| g == name),
                unstaged: Vec::new(),
                staged: Vec::new(),
            });
            groups.len() - 1
        })
    };
    for name in &wt.groups {
        ensure(&mut groups, name);
    }
    let mut out = Grouped::default();
    for (entries, staged) in [(&status.unstaged, false), (&status.staged, true)] {
        for e in entries {
            match wt.group_of(&e.path, rules) {
                Some(name) => {
                    let i = ensure(&mut groups, name);
                    if staged { &mut groups[i].staged } else { &mut groups[i].unstaged }.push(e.clone());
                }
                None => if staged { &mut out.staged } else { &mut out.unstaged }.push(e.clone()),
            }
        }
    }
    for r in rules {
        if !r.patterns.is_empty() {
            ensure(&mut groups, &r.name);
        }
    }
    // rule groups come after the app's, in the rules file's order
    let rank = |g: &Group| {
        wt.groups
            .iter()
            .position(|n| *n == g.name)
            .unwrap_or_else(|| wt.groups.len() + rules.iter().position(|r| r.name == g.name).unwrap_or(rules.len()))
    };
    groups.sort_by_key(rank);
    out.groups = groups;
    out
}

/// What the rules editor starts with when the repo has no rules file: how the file works and an example,
/// all commented out, so the file it makes has no groups until some are uncommented.
pub const RULES_EXAMPLE: &str = "\
# Change groups: files whose path matches a pattern go into that group by themselves.
# [Name] starts a group; each line under it is a pattern. The first group that matches wins.
#   web/            a folder (no * or ?: matches part of the path)
#   schema          any path containing \"schema\"
#   *.css           a file name anywhere (no / in the pattern)
#   server/**/*.rs  ** spans folders; * and ? stay within one
# Remove the # in front of the lines below to try it.
#
# [Front end]
# web/
# *.css
#
# [Back end]
# server/**/*.rs
#
# [Database]
# migrations/
";

/// One line naming the groups `text` defines, for under the rules editor.
pub fn rules_summary(text: &str) -> String {
    let groups = parse_rules(text);
    if groups.is_empty() {
        return "No groups yet.".into();
    }
    let parts: Vec<String> = groups
        .iter()
        .map(|g| match g.patterns.len() {
            1 => format!("{}: 1 pattern", g.name),
            n => format!("{}: {n} patterns", g.name),
        })
        .collect();
    format!("{} group{}: {}", groups.len(), if groups.len() == 1 { "" } else { "s" }, parts.join(", "))
}

/// The hover text of the Rules button: whether the repo has a rules file, and what is in it.
pub fn rules_button_hover(rules: Option<&str>) -> String {
    match rules {
        None => format!("Rules that put files in groups by their path. No {GROUP_RULES_FILE} yet: click to make one."),
        Some(text) => format!("Edit {GROUP_RULES_FILE}. {}", rules_summary(text)),
    }
}

/// What saving `text` in the rules editor does to the file.
#[derive(Debug, PartialEq, Eq)]
pub enum RulesSave {
    Write,
    Delete,
    /// No file, and nothing written: no file is made.
    Nothing,
}

pub fn rules_save(file_exists: bool, text: &str) -> RulesSave {
    match (text.trim().is_empty(), file_exists) {
        (true, true) => RulesSave::Delete,
        (true, false) => RulesSave::Nothing,
        (false, _) => RulesSave::Write,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitout_core::model::ChangeKind;

    #[test]
    fn the_example_makes_no_groups_until_uncommented() {
        assert!(parse_rules(RULES_EXAMPLE).is_empty());
        let uncommented: String = RULES_EXAMPLE
            .lines()
            .skip(8)
            .map(|l| l.trim_start_matches("# ").trim_start_matches('#'))
            .collect::<Vec<_>>()
            .join("\n");
        let names: Vec<String> = parse_rules(&uncommented).into_iter().map(|g| g.name).collect();
        assert_eq!(names, ["Front end", "Back end", "Database"]);
        assert!(pattern_matches("server/**/*.rs", "server/api/user.rs"));
    }

    #[test]
    fn the_summary_names_each_group() {
        assert_eq!(rules_summary(""), "No groups yet.");
        assert_eq!(rules_summary(RULES_EXAMPLE), "No groups yet.");
        assert_eq!(rules_summary("[Web]\nweb/\n*.css\n[DB]\nmigrations/"), "2 groups: Web: 2 patterns, DB: 1 pattern");
        assert_eq!(rules_summary("[Empty]"), "1 group: Empty: 0 patterns");
        assert!(rules_button_hover(None).contains("No .gitout-groups yet"));
        assert_eq!(rules_button_hover(Some("[DB]\ndb/")), "Edit .gitout-groups. 1 group: DB: 1 pattern");
    }

    #[test]
    fn saving_the_example_makes_a_file_with_no_groups() {
        assert_eq!(rules_save(false, RULES_EXAMPLE), RulesSave::Write, "the template, all comments");
        assert!(parse_rules(RULES_EXAMPLE).is_empty());
        assert_eq!(rules_save(false, ""), RulesSave::Nothing);
        assert_eq!(rules_save(false, "[DB]\ndb/"), RulesSave::Write);
        assert_eq!(rules_save(true, RULES_EXAMPLE), RulesSave::Write, "an existing file keeps its comments");
        assert_eq!(rules_save(true, "  \n"), RulesSave::Delete);
    }

    fn e(path: &str) -> StatusEntry {
        StatusEntry { path: path.into(), old_path: None, kind: ChangeKind::Modified }
    }

    fn status(unstaged: &[&str], staged: &[&str]) -> WorkingStatus {
        WorkingStatus {
            unstaged: unstaged.iter().map(|p| e(p)).collect(),
            staged: staged.iter().map(|p| e(p)).collect(),
            conflicted: vec![],
        }
    }

    fn names(entries: &[StatusEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.path.as_str()).collect()
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    const RULES: &str = "\
# Gitout change groups
stray/line
[Front end]
web/
*.css

[Back end]
crates/**/*.rs
[DB]
schema
migrations/??_*.sql
[Front end]
assets/
";

    #[test]
    fn parses_rules() {
        let r = parse_rules(RULES);
        assert_eq!(r.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Front end", "Back end", "DB"]);
        assert_eq!(r[0].patterns, ["web/", "*.css", "assets/"], "a repeated header adds to the group");
        assert_eq!(r[2].patterns, ["schema", "migrations/??_*.sql"]);
    }

    #[test]
    fn partial_patterns() {
        assert!(pattern_matches("web/", "web/a/b.ts"));
        assert!(pattern_matches("/web/", "web/a.ts"), "a leading / is the repo root");
        assert!(!pattern_matches("web/", "app/web/a.ts"), "a folder pattern is anchored");
        assert!(!pattern_matches("web/", "website/a.ts"));
        assert!(pattern_matches("schema", "db/schema.sql"));
        assert!(pattern_matches("schema", "schema/x"));
        assert!(!pattern_matches("schema", "db/scheme.sql"));
        assert!(!pattern_matches("  ", "anything"));
    }

    #[test]
    fn glob_patterns() {
        assert!(pattern_matches("*.css", "web/deep/app.css"), "no slash: the file name");
        assert!(pattern_matches("*.css", "app.css"));
        assert!(!pattern_matches("*.css", "app.css.map"));
        assert!(pattern_matches("crates/**/*.rs", "crates/a/src/lib.rs"));
        assert!(pattern_matches("crates/**/*.rs", "crates/lib.rs"), "**/ can be no folder");
        assert!(!pattern_matches("crates/**/*.rs", "crates/a/Cargo.toml"));
        assert!(pattern_matches("crates/*/Cargo.toml", "crates/a/Cargo.toml"));
        assert!(!pattern_matches("crates/*/Cargo.toml", "crates/a/b/Cargo.toml"), "* stays in one folder");
        assert!(pattern_matches("migrations/??_*.sql", "migrations/01_init.sql"));
        assert!(!pattern_matches("migrations/??_*.sql", "migrations/1_init.sql"));
        assert!(pattern_matches("docs/**", "docs/a/b/c.md"));
        assert!(pattern_matches("**/test_*", "a/b/test_x.py"));
        assert!(pattern_matches("**/test_*", "test_x.py"));
    }

    #[test]
    fn rules_group_files_first_match_wins() {
        let rules = parse_rules(RULES);
        let st = status(&["web/app.css", "crates/x/lib.rs", "db/schema.sql", "README.md"], &["web/index.html"]);
        let g = group(&st, &rules, &WorktreeGroups::default());
        assert_eq!(g.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Front end", "Back end", "DB"]);
        assert_eq!(names(&g.groups[0].unstaged), ["web/app.css"], "web/ and *.css both match: one group only");
        assert_eq!(names(&g.groups[0].staged), ["web/index.html"]);
        assert_eq!(names(&g.unstaged), ["README.md"]);
        assert!(g.staged.is_empty());
        assert!(g.groups.iter().all(|g| g.has_rules && g.auto && !g.manual));
    }

    #[test]
    fn manual_assignment_beats_rules_and_can_ungroup() {
        let rules = parse_rules(RULES);
        let mut wt = WorktreeGroups::default();
        wt.assign(&strings(&["web/app.css", "README.md"]), Some("Docs"));
        wt.assign(&strings(&["db/schema.sql"]), None);
        let st = status(&["web/app.css", "README.md", "db/schema.sql", "web/x.ts"], &[]);
        let g = group(&st, &rules, &wt);
        let docs = g.group("Docs").unwrap();
        assert!(docs.manual && !docs.has_rules);
        assert_eq!(names(&docs.unstaged), ["web/app.css", "README.md"], "added by hand though no rule matches");
        assert_eq!(names(&g.group("Front end").unwrap().unstaged), ["web/x.ts"]);
        assert_eq!(names(&g.unstaged), ["db/schema.sql"], "explicitly in no group");
        assert!(g.group("DB").unwrap().is_empty(), "a rule group is shown (as a tab) with no files too");
        assert_eq!(
            g.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            ["Docs", "Front end", "Back end", "DB"],
            "the app's groups come first, then the rules file's"
        );
    }

    #[test]
    fn auto_off_skips_rules_but_keeps_hand_added_files() {
        let rules = parse_rules(RULES);
        let mut wt = WorktreeGroups::default();
        wt.assign(&strings(&["notes.txt"]), Some("Front end"));
        wt.set_auto("Front end", false);
        let st = status(&["web/a.ts", "notes.txt", "x/schema/web/"], &[]);
        let g = group(&st, &rules, &wt);
        let fe = g.group("Front end").unwrap();
        assert!(!fe.auto && fe.has_rules);
        assert_eq!(names(&fe.unstaged), ["notes.txt"]);
        assert_eq!(names(&g.unstaged), ["web/a.ts"], "its rule no longer applies");
        assert_eq!(names(&g.group("DB").unwrap().unstaged), ["x/schema/web/"], "falls through to the next rule");
    }

    #[test]
    fn reordered_tabs_keep_their_order_rule_groups_too() {
        let rules = parse_rules(RULES);
        let mut settings = Settings::default();
        let wd = Path::new("/w");
        let mut actions = vec![
            Action::EditGroups(GroupEdit::Add("Docs".into())),
            Action::EditGroups(GroupEdit::Reorder(strings(&["DB", "Docs", "Front end", "Back end"]))),
        ];
        apply_edits(&mut actions, &mut settings, wd);
        let g = group(&status(&[], &[]), &rules, settings.groups(wd).unwrap());
        let order: Vec<&str> = g.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(order, ["DB", "Docs", "Front end", "Back end"]);
        assert!(g.group("DB").unwrap().has_rules, "a moved rule group still comes from the rules");
    }

    #[test]
    fn empty_app_groups_stay_until_deleted() {
        let mut wt = WorktreeGroups::default();
        wt.assign(&strings(&["a.rs"]), Some("Back end"));
        wt.add_group("Later");
        let committed = status(&[], &[]);
        wt.prune(&committed);
        assert!(wt.files.is_empty(), "a file with no changes leaves its group");
        let g = group(&committed, &[], &wt);
        assert_eq!(
            g.groups.iter().map(|g| (g.name.as_str(), g.len())).collect::<Vec<_>>(),
            [("Back end", 0), ("Later", 0)]
        );
        wt.delete("Back end");
        assert_eq!(wt.groups, ["Later"]);
    }

    #[test]
    fn rename_and_delete_follow_files_and_auto() {
        let rules = parse_rules(RULES);
        let mut wt = WorktreeGroups::default();
        wt.assign(&strings(&["a", "b"]), Some("X"));
        wt.assign(&strings(&["web/c"]), Some("Y"));
        wt.set_auto("X", false);
        assert!(!wt.rename("X", "Y"), "names stay unique");
        assert!(wt.rename("X", "Z"));
        assert_eq!(wt.groups, ["Z", "Y"]);
        assert_eq!(wt.group_of("a", &rules), Some("Z"));
        assert!(wt.auto_off.contains("Z") && !wt.auto_off.contains("X"));
        wt.delete("Y");
        assert_eq!(wt.group_of("web/c", &rules), Some("Front end"), "back to what the rules say");
    }

    #[test]
    fn group_paths_and_commit_paths() {
        let mut renamed = e("new.rs");
        renamed.old_path = Some("old.rs".into());
        renamed.kind = ChangeKind::Renamed;
        let g = Group {
            name: "G".into(),
            has_rules: false,
            auto: true,
            manual: true,
            unstaged: vec![e("a.rs"), e("new.rs")],
            staged: vec![e("a.rs"), renamed],
        };
        assert_eq!(g.len(), 2);
        assert_eq!(g.commit_paths(), ["a.rs", "new.rs", "old.rs"]);
    }

    #[test]
    fn edits_apply_to_the_worktree_and_remember_names() {
        let mut settings = Settings::default();
        let wd = Path::new("/w");
        let mut actions = vec![
            Action::Refresh,
            Action::EditGroups(GroupEdit::Assign { paths: strings(&["a", "b"]), group: Some("Back end".into()) }),
            Action::EditGroups(GroupEdit::Add("DB".into())),
            Action::EditGroups(GroupEdit::SetAuto { group: "Front end".into(), on: false }),
            Action::EditGroups(GroupEdit::Rename { old: "DB".into(), new: "Database".into() }),
            Action::EditGroups(GroupEdit::Assign { paths: strings(&["b"]), group: None }),
        ];
        apply_edits(&mut actions, &mut settings, wd);
        assert!(matches!(actions.as_slice(), [Action::Refresh]), "other actions are left");
        let wt = settings.groups(wd).unwrap();
        assert_eq!(wt.groups, ["Back end", "Database"]);
        assert_eq!(wt.files.get("a"), Some(&Some("Back end".into())));
        assert_eq!(wt.files.get("b"), Some(&None));
        assert!(wt.auto_off.contains("Front end"));
        assert_eq!(settings.group_names, ["Database", "DB", "Back end"]);

        let mut actions = vec![
            Action::EditGroups(GroupEdit::Rename { old: "Back end".into(), new: "Database".into() }),
            Action::EditGroups(GroupEdit::Delete("Back end".into())),
            Action::EditGroups(GroupEdit::Delete("Database".into())),
            Action::EditGroups(GroupEdit::SetAuto { group: "Front end".into(), on: true }),
            Action::EditGroups(GroupEdit::Assign { paths: strings(&["b"]), group: None }),
        ];
        apply_edits(&mut actions, &mut settings, wd);
        assert_eq!(settings.group_names[0], "Database", "a refused rename is not remembered");
        assert_eq!(settings.groups(wd).unwrap().files.len(), 1, "only the explicit ungroup is left");
    }

    #[test]
    fn group_names_are_checked() {
        assert_eq!(valid_name("  Front end "), Ok("Front end".into()));
        assert!(valid_name(" ").is_err());
        assert!(valid_name("a[b]").is_err());
    }

    #[test]
    fn worktree_groups_round_trip() {
        let mut wt = WorktreeGroups::default();
        wt.assign(&strings(&["a"]), Some("X"));
        wt.assign(&strings(&["b"]), None);
        wt.set_auto("R", false);
        let back: WorktreeGroups = serde_json::from_str(&serde_json::to_string(&wt).unwrap()).unwrap();
        assert_eq!(back, wt);
    }
}
