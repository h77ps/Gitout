//! Working copy: conflicts, unstaged and staged files, commit box, diff.

use egui::{RichText, Ui};
use egui_phosphor::regular as icon;
use gitout_core::Op;
use gitout_core::model::{ChangeKind, ConflictSide, DiffTarget, RepoState, StatusEntry};

use crate::dialogs::Dialog;
use crate::file_tree::{self, Node};
use crate::settings::{FileDoubleClick, Settings};
use crate::tab::{Action, RepoTab};
use crate::theme;
use crate::views::diff::{self, DiffMode};

pub fn show(ui: &mut Ui, tab: &mut RepoTab, settings: &mut Settings, actions: &mut Vec<Action>) {
    egui::Panel::left("changes_list").resizable(true).default_size(340.0).min_size(220.0).show(ui, |ui| {
        egui::Panel::bottom("commit_box").resizable(false).show(ui, |ui| commit_box(ui, tab, actions));
        egui::CentralPanel::no_frame().show(ui, |ui| {
            layout_toggle(ui, &mut settings.changes_tree);
            let tree = settings.changes_tree;
            let double_click = settings.file_double_click;
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| file_lists(ui, tab, tree, double_click, actions));
        });
    });
    egui::CentralPanel::default_margins().show(ui, |ui| {
        let Some(sel) = &tab.selected_change else {
            ui.centered_and_justified(|ui| ui.weak("Select a file to see its changes"));
            return;
        };
        let mode = if sel.staged { DiffMode::Staged } else { DiffMode::Unstaged };
        let conflicted = tab.snapshot.as_ref().is_some_and(|s| s.status.conflicted.iter().any(|c| c.path == sel.path));
        match &tab.working_diff {
            Some(d) => {
                let mode = if conflicted { DiffMode::ReadOnly } else { mode };
                diff::show(ui, d, mode, &mut tab.line_selection, settings, actions)
            }
            None => {
                ui.weak("No changes to show");
            }
        }
    });
}

fn split_path(p: &str) -> (&str, &str) {
    match p.rfind('/') {
        Some(i) => (&p[..=i], &p[i + 1..]),
        None => ("", p),
    }
}

fn entry_row(ui: &mut Ui, e: &StatusEntry, selected: bool, show_dir: bool) -> egui::Response {
    let (dir, file) = split_path(&e.path);
    ui.horizontal(|ui| {
        theme::kind_badge(ui, e.kind);
        let mut job = egui::text::LayoutJob::default();
        let style = ui.style();
        let strong = style.visuals.strong_text_color();
        let weak = style.visuals.weak_text_color();
        let font = egui::TextStyle::Body.resolve(style);
        job.append(file, 0.0, egui::TextFormat::simple(font.clone(), strong));
        if show_dir && !dir.is_empty() {
            job.append(&format!("  {}", dir.trim_end_matches('/')), 0.0, egui::TextFormat::simple(font.clone(), weak));
        }
        if let Some(old) = &e.old_path {
            job.append(&format!("  ← {old}"), 0.0, egui::TextFormat::simple(font, weak));
        }
        ui.add(egui::Button::selectable(selected, job).truncate()).on_hover_text(&e.path)
    })
    .inner
}

fn section_header(ui: &mut Ui, title: &str, count: usize, add_buttons: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(theme::section_title(format!("{title}  {count}")));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add_buttons);
    });
}

/// Paths to stage/unstage for `entries`: staged renames also need their old path.
fn op_paths<'a>(entries: impl IntoIterator<Item = &'a StatusEntry>, staged: bool) -> Vec<String> {
    let mut paths = Vec::new();
    for e in entries {
        paths.push(e.path.clone());
        if staged && let Some(old) = &e.old_path {
            paths.push(old.clone());
        }
    }
    paths
}

/// Confirmation for discarding unstaged changes in `paths`.
fn discard_dialog(title: &str, what: &str, paths: Vec<String>) -> Action {
    Action::Dialog(Dialog::Confirm {
        title: title.into(),
        message: format!("{what}? Untracked files will be deleted. This cannot be undone."),
        op: Op::Discard { paths },
        danger: true,
    })
}

/// The list of unstaged or staged entries, flat or as a folder tree.
struct EntryList<'a> {
    entries: &'a [StatusEntry],
    staged: bool,
    selected: Option<(&'a str, bool)>,
    double_click: FileDoubleClick,
}

/// What double-clicking a file does, per the setting.
fn double_click_action(mode: FileDoubleClick, e: &StatusEntry, staged: bool) -> Option<Action> {
    let paths = op_paths([e], staged);
    match mode {
        FileDoubleClick::ToggleStaged if staged => Some(Action::Run(Op::Unstage { paths })),
        FileDoubleClick::ToggleStaged => Some(Action::Run(Op::Stage { paths })),
        FileDoubleClick::DiffTool => Some(Action::DiffTool {
            target: if staged { DiffTarget::Staged } else { DiffTarget::Unstaged },
            path: e.path.clone(),
        }),
        FileDoubleClick::Nothing => None,
    }
}

impl EntryList<'_> {
    fn show(&self, ui: &mut Ui, tree: bool, actions: &mut Vec<Action>) {
        if tree {
            let nodes = file_tree::build(self.entries.iter().map(|e| e.path.as_str()));
            self.nodes(ui, &nodes, actions);
        } else {
            for e in self.entries {
                self.file(ui, e, true, actions);
            }
        }
    }

    fn nodes(&self, ui: &mut Ui, nodes: &[Node], actions: &mut Vec<Action>) {
        for n in nodes {
            match n {
                Node::File { index, .. } => self.file(ui, &self.entries[*index], false, actions),
                Node::Dir { name, path, children, files } => {
                    let header = RichText::new(format!("{}  {name}", icon::FOLDER_SIMPLE));
                    let r = egui::CollapsingHeader::new(header)
                        .id_salt(("changes_dir", self.staged, path.as_str()))
                        .default_open(true)
                        .show(ui, |ui| self.nodes(ui, children, actions));
                    let r = r.header_response.on_hover_text(format!("{path} ({} file(s))", files.len()));
                    r.context_menu(|ui| self.dir_menu(ui, path, files, actions));
                }
            }
        }
    }

    fn dir_menu(&self, ui: &mut Ui, path: &str, files: &[usize], actions: &mut Vec<Action>) {
        let entries = files.iter().map(|&i| &self.entries[i]);
        let paths = op_paths(entries, self.staged);
        if self.staged {
            if ui.button("Unstage folder").clicked() {
                actions.push(Action::Run(Op::Unstage { paths }));
                ui.close();
            }
        } else {
            if ui.button("Stage folder").clicked() {
                actions.push(Action::Run(Op::Stage { paths: paths.clone() }));
                ui.close();
            }
            if ui.button("Discard folder changes").clicked() {
                let what = format!("Discard all unstaged changes in {} file(s) under {path}/", paths.len());
                actions.push(discard_dialog("Discard folder changes", &what, paths));
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Copy path").clicked() {
            actions.push(Action::Copy(path.to_string()));
            ui.close();
        }
    }

    fn file(&self, ui: &mut Ui, e: &StatusEntry, show_dir: bool, actions: &mut Vec<Action>) {
        let staged = self.staged;
        let r = entry_row(ui, e, self.selected == Some((e.path.as_str(), staged)), show_dir);
        let paths = op_paths([e], staged);
        if r.clicked() {
            actions.push(Action::SelectChange { path: e.path.clone(), staged });
        }
        if r.double_clicked()
            && let Some(a) = double_click_action(self.double_click, e, staged)
        {
            actions.push(a);
        }
        r.context_menu(|ui| {
            if staged {
                if ui.button("Unstage").clicked() {
                    actions.push(Action::Run(Op::Unstage { paths: paths.clone() }));
                    ui.close();
                }
            } else {
                if ui.button("Stage").clicked() {
                    actions.push(Action::Run(Op::Stage { paths: paths.clone() }));
                    ui.close();
                }
                let what = if e.kind == ChangeKind::Untracked { "Delete file" } else { "Discard changes" };
                if ui.button(what).clicked() {
                    actions.push(Action::Dialog(Dialog::Confirm {
                        title: what.into(),
                        message: format!("{what} in {}? This cannot be undone.", e.path),
                        op: Op::Discard { paths: paths.clone() },
                        danger: true,
                    }));
                    ui.close();
                }
            }
            ui.separator();
            let target = if staged { DiffTarget::Staged } else { DiffTarget::Unstaged };
            if ui.button("Open in diff tool").clicked() {
                actions.push(Action::DiffTool { target: target.clone(), path: e.path.clone() });
                ui.close();
            }
            if (staged || e.kind != ChangeKind::Untracked) && ui.button("Open in external diff tool").clicked() {
                actions.push(Action::ExternalDiffTool { target, path: e.path.clone() });
                ui.close();
            }
            if ui.button("Copy path").clicked() {
                actions.push(Action::Copy(e.path.clone()));
                ui.close();
            }
        });
    }
}

fn layout_toggle(ui: &mut Ui, tree: &mut bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.selectable_value(tree, false, format!("{}  List", icon::LIST_BULLETS)).on_hover_text("Flat list of files");
        ui.selectable_value(tree, true, format!("{}  Tree", icon::TREE_VIEW)).on_hover_text("Files grouped by folder");
    });
    ui.add_space(2.0);
}

fn file_lists(ui: &mut Ui, tab: &mut RepoTab, tree: bool, double_click: FileDoubleClick, actions: &mut Vec<Action>) {
    let Some(snap) = &tab.snapshot else {
        ui.spinner();
        return;
    };
    let status = &snap.status;
    let sel = tab.selected_change.as_ref().map(|s| (s.path.as_str(), s.staged));

    if !status.conflicted.is_empty() {
        section_header(ui, "Conflicts", status.conflicted.len(), |_| {});
        for c in &status.conflicted {
            let selected = sel == Some((c.path.as_str(), false));
            ui.horizontal(|ui| {
                ui.label(RichText::new("!").monospace().color(theme::WARNING).strong());
                let r =
                    ui.add(egui::Button::selectable(selected, c.path.as_str()).truncate()).on_hover_text(c.describe());
                let mergeable = c.ours && c.theirs;
                if r.clicked() {
                    actions.push(Action::SelectChange { path: c.path.clone(), staged: false });
                }
                if r.double_clicked() && mergeable {
                    actions.push(Action::MergeTool(c.path.clone()));
                }
                r.context_menu(|ui| {
                    if mergeable && ui.button("Open in merge tool").clicked() {
                        actions.push(Action::MergeTool(c.path.clone()));
                        ui.close();
                    }
                    if ui.button("Open in external merge tool").clicked() {
                        actions.push(Action::ExternalMergeTool(c.path.clone()));
                        ui.close();
                    }
                    if ui.button("Copy path").clicked() {
                        actions.push(Action::Copy(c.path.clone()));
                        ui.close();
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.weak(c.describe());
                let resolve = |side| Action::Run(Op::ResolveConflict { path: c.path.clone(), side });
                if c.ours
                    && c.theirs
                    && ui
                        .add(theme::primary_button(ui, "Resolve…").small())
                        .on_hover_text("Open in the merge tool (double-click the file)")
                        .clicked()
                {
                    actions.push(Action::MergeTool(c.path.clone()));
                }
                if ui.small_button("Use ours").clicked() {
                    actions.push(resolve(ConflictSide::Ours));
                }
                if ui.small_button("Use theirs").clicked() {
                    actions.push(resolve(ConflictSide::Theirs));
                }
                if ui
                    .small_button("Mark resolved")
                    .on_hover_text("Stage the file as it is in the working tree")
                    .clicked()
                {
                    actions.push(Action::Run(Op::MarkResolved { paths: vec![c.path.clone()] }));
                }
            });
        }
        ui.separator();
    }

    section_header(ui, "Unstaged", status.unstaged.len(), |ui| {
        if !status.unstaged.is_empty() {
            if ui.small_button("Stage all").clicked() {
                actions.push(Action::Run(Op::StageAll));
            }
            if ui.small_button("Discard all").clicked() {
                let paths = op_paths(&status.unstaged, false);
                let what = format!("Discard all unstaged changes in {} file(s)", paths.len());
                actions.push(discard_dialog("Discard all changes", &what, paths));
            }
        }
    });
    EntryList { entries: &status.unstaged, staged: false, selected: sel, double_click }.show(ui, tree, actions);
    ui.separator();

    section_header(ui, "Staged", status.staged.len(), |ui| {
        if !status.staged.is_empty() && ui.small_button("Unstage all").clicked() {
            actions.push(Action::Run(Op::UnstageAll));
        }
    });
    EntryList { entries: &status.staged, staged: true, selected: sel, double_click }.show(ui, tree, actions);
    if status.is_clean() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| ui.weak("Working tree clean"));
    }
}

fn commit_box(ui: &mut Ui, tab: &mut RepoTab, actions: &mut Vec<Action>) {
    let Some(snap) = &tab.snapshot else { return };
    let merging = snap.state == RepoState::Merging;
    let has_conflicts = !snap.status.conflicted.is_empty();
    let staged = !snap.status.staged.is_empty();
    let unborn = snap.head.unborn;
    ui.add_space(4.0);
    let hint = if merging { "Merge commit message (leave empty for default)" } else { "Commit message" };
    let edit = ui.add(
        egui::TextEdit::multiline(&mut tab.commit_msg)
            .hint_text(hint)
            .desired_rows(4)
            .desired_width(f32::INFINITY)
            .id_salt("commit_msg"),
    );
    let summary_len = tab.commit_msg.lines().next().map(|l| l.chars().count()).unwrap_or(0);
    ui.horizontal(|ui| {
        let was = tab.amend;
        ui.add_enabled(!merging && !unborn, egui::Checkbox::new(&mut tab.amend, "Amend"))
            .on_hover_text("Replace the last commit");
        if tab.amend
            && !was
            && tab.commit_msg.trim().is_empty()
            && let Some(m) = tab.head_message()
        {
            tab.commit_msg = m;
        }
        ui.checkbox(&mut tab.signoff, "Sign-off");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let color = if summary_len > 72 {
                theme::ERROR
            } else if summary_len > 50 {
                theme::WARNING
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(RichText::new(summary_len.to_string()).small().color(color)).on_hover_text("Summary line length");
        });
    });
    let msg_empty = tab.commit_msg.trim().is_empty();
    let (label, enabled) = if merging {
        ("Commit merge", !has_conflicts)
    } else if tab.amend {
        ("Amend last commit", !msg_empty)
    } else {
        ("Commit", staged && !msg_empty)
    };
    let shortcut = edit.has_focus() && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
    let clicked = ui
        .add_enabled(
            enabled,
            theme::primary_button(ui, RichText::new(label).family(theme::semibold()))
                .min_size(egui::vec2(ui.available_width(), 30.0)),
        )
        .on_hover_text("Ctrl+Enter")
        .clicked();
    if enabled && (clicked || shortcut) {
        if merging && msg_empty {
            actions.push(Action::Run(Op::Continue));
        } else {
            actions.push(Action::Run(Op::Commit {
                message: tab.commit_msg.clone(),
                amend: tab.amend,
                signoff: tab.signoff,
                allow_empty: false,
            }));
        }
    }
    if !merging
        && !tab.amend
        && let Some(head) = tab.snapshot.as_ref().and_then(|s| s.head.commit.clone())
    {
        let summary = tab.head_message().map(|m| m.lines().next().unwrap_or_default().to_string());
        let hover = match summary {
            Some(s) => format!("Undo \"{s}\": its changes go back to the staged files"),
            None => "Undo the last commit: its changes go back to the staged files".into(),
        };
        let button = egui::Button::new(
            RichText::new(format!("{}  Uncommit last commit", egui_phosphor::regular::ARROW_U_UP_LEFT)).small(),
        )
        .frame(false);
        if ui.add(button).on_hover_text(hover).clicked() {
            actions.push(Action::Uncommit(head));
        }
    }
    ui.add_space(4.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, old: Option<&str>) -> StatusEntry {
        StatusEntry { path: path.into(), old_path: old.map(Into::into), kind: ChangeKind::Modified }
    }

    #[test]
    fn op_paths_include_old_rename_path_only_when_staged() {
        let es = [entry("a/new.rs", Some("a/old.rs")), entry("b.rs", None)];
        assert_eq!(op_paths(&es, true), ["a/new.rs", "a/old.rs", "b.rs"]);
        assert_eq!(op_paths(&es, false), ["a/new.rs", "b.rs"]);
    }

    #[test]
    fn discard_dialog_wraps_paths_in_a_dangerous_confirm() {
        match discard_dialog("T", "Discard 1 file(s) under a/", vec!["a/x".into()]) {
            Action::Dialog(Dialog::Confirm { op: Op::Discard { paths }, danger, message, .. }) => {
                assert_eq!(paths, ["a/x"]);
                assert!(danger);
                assert!(message.starts_with("Discard 1 file(s) under a/?"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn both_layouts_render_without_actions() {
        let es = [entry("src/app/main.rs", None), entry("src/lib.rs", Some("src/old.rs")), entry("README.md", None)];
        let ctx = egui::Context::default();
        for tree in [false, true] {
            for staged in [false, true] {
                let mut actions = Vec::new();
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    EntryList {
                        entries: &es,
                        staged,
                        selected: Some(("src/lib.rs", staged)),
                        double_click: FileDoubleClick::default(),
                    }
                    .show(ui, tree, &mut actions);
                });
                out.textures_delta.clear();
                assert!(actions.is_empty());
            }
        }
    }

    #[test]
    fn double_click_follows_the_setting() {
        let e = entry("src/a.rs", None);
        let paths = |a: Option<Action>| match a {
            Some(Action::Run(Op::Stage { paths })) => format!("stage {paths:?}"),
            Some(Action::Run(Op::Unstage { paths })) => format!("unstage {paths:?}"),
            Some(Action::DiffTool { target, path }) => format!("diff tool {target:?} {path}"),
            None => "nothing".into(),
            Some(other) => panic!("{other:?}"),
        };
        assert_eq!(paths(double_click_action(FileDoubleClick::ToggleStaged, &e, false)), r#"stage ["src/a.rs"]"#);
        assert_eq!(paths(double_click_action(FileDoubleClick::ToggleStaged, &e, true)), r#"unstage ["src/a.rs"]"#);
        assert_eq!(paths(double_click_action(FileDoubleClick::DiffTool, &e, true)), "diff tool Staged src/a.rs");
        assert_eq!(paths(double_click_action(FileDoubleClick::Nothing, &e, false)), "nothing");
    }

    #[test]
    fn splits_paths() {
        assert_eq!(split_path("a/b/c.rs"), ("a/b/", "c.rs"));
        assert_eq!(split_path("c.rs"), ("", "c.rs"));
    }
}
