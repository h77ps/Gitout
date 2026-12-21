//! Working copy: conflicts, unstaged and staged files, commit box, diff. With change groups on,
//! files are also sorted into named groups that are committed one at a time.

use std::collections::BTreeSet;

use egui::{RichText, Ui};
use egui_phosphor::regular as icon;
use gitout_core::Op;
use gitout_core::model::{ChangeKind, ConflictSide, DiffTarget, GROUP_RULES_FILE, RepoState, StatusEntry};

use crate::change_groups::{self, Group, GroupEdit, Grouped, WorktreeGroups};
use crate::dialogs::Dialog;
use crate::file_tree::{self, Node};
use crate::settings::{FileDoubleClick, Settings};
use crate::tab::{Action, RepoTab};
use crate::theme;
use crate::views::diff::{self, DiffMode};

/// Files being dragged onto a change group.
#[derive(Debug, Clone)]
struct DraggedFiles(Vec<String>);

/// How many reused names "Move to group" offers besides this worktree's groups.
const MENU_NAMES: usize = 10;

pub fn show(ui: &mut Ui, tab: &mut RepoTab, settings: &mut Settings, actions: &mut Vec<Action>) {
    let grouped = grouping(tab, settings);
    if let Some(g) = &grouped {
        tab.change_order = display_order(g);
        tab.file_picks.picked.retain(|p| tab.change_order.contains(p));
    }
    let names = grouped.as_ref().map(|g| menu_names(g, &settings.group_names)).unwrap_or_default();
    egui::Panel::left("changes_list").resizable(true).default_size(340.0).min_size(220.0).show(ui, |ui| {
        egui::Panel::bottom("commit_box")
            .resizable(false)
            .show(ui, |ui| commit_box(ui, tab, grouped.as_ref(), actions));
        egui::CentralPanel::no_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                layout_toggle(ui, &mut settings.changes_tree);
                if grouped.is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        group_toolbar(ui, tab, &names, actions)
                    });
                }
            });
            ui.add_space(2.0);
            let tree = settings.changes_tree;
            let double_click = settings.file_double_click;
            let ctx = grouped.as_ref().map(|g| GroupCtx { grouped: g, picked: &tab.file_picks.picked, names: &names });
            if ctx.is_some() {
                pick_keys(ui, tab, actions);
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| file_lists(ui, tab, tree, double_click, ctx.as_ref(), actions));
            drag_label(ui);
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

/// The working copy in groups, when change groups are on. Forgets hand-placed files that have no
/// changes any more.
fn grouping(tab: &RepoTab, settings: &mut Settings) -> Option<Grouped> {
    if !settings.change_groups {
        return None;
    }
    let snap = tab.snapshot.as_ref()?;
    let status = &snap.status;
    if let Some(wt) = settings.groups(&snap.workdir)
        && wt.files.keys().any(|p| !status.staged.iter().chain(&status.unstaged).any(|e| &e.path == p))
    {
        settings.edit_groups(&snap.workdir, |wt| wt.prune(status));
    }
    let rules = snap.group_rules.as_deref().map(change_groups::parse_rules).unwrap_or_default();
    let empty = WorktreeGroups::default();
    Some(change_groups::group(status, &rules, settings.groups(&snap.workdir).unwrap_or(&empty)))
}

/// Every grouped and ungrouped file, each once, in the order shown (for Shift+click ranges).
fn display_order(g: &Grouped) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let all = g.groups.iter().flat_map(|g| g.unstaged.iter().chain(&g.staged)).chain(&g.unstaged).chain(&g.staged);
    all.filter(|e| seen.insert(e.path.as_str())).map(|e| e.path.clone()).collect()
}

/// Names "Move to group" offers: this worktree's groups, then names used before.
fn menu_names(g: &Grouped, recent: &[String]) -> Vec<String> {
    let mut names: Vec<String> = g.groups.iter().map(|g| g.name.clone()).collect();
    let extra: Vec<String> = recent.iter().filter(|n| !names.contains(n)).take(MENU_NAMES).cloned().collect();
    names.extend(extra);
    names
}

/// What a group command acts on: the picked files when `path` is one of them, else `path` alone.
fn targets(picked: &BTreeSet<String>, order: &[String], path: &str) -> Vec<String> {
    if picked.contains(path) { picked_in_order(picked, order) } else { vec![path.to_string()] }
}

fn picked_in_order(picked: &BTreeSet<String>, order: &[String]) -> Vec<String> {
    order.iter().filter(|p| picked.contains(*p)).cloned().collect()
}

/// What the Changes list needs to show groups.
struct GroupCtx<'a> {
    grouped: &'a Grouped,
    picked: &'a BTreeSet<String>,
    /// Choices for "Move to group".
    names: &'a [String],
}

impl GroupCtx<'_> {
    /// The group `path` is in.
    fn group_of(&self, path: &str) -> Option<&str> {
        let has = |es: &[StatusEntry]| es.iter().any(|e| e.path == path);
        self.grouped.groups.iter().find(|g| has(&g.unstaged) || has(&g.staged)).map(|g| g.name.as_str())
    }

    /// "Move to group ▸", "New group…" and "Remove from group" for `paths`.
    fn menu_items(&self, ui: &mut Ui, paths: &[String], actions: &mut Vec<Action>) {
        group_menu_items(ui, paths, self.names, paths.iter().any(|p| self.group_of(p).is_some()), actions);
    }
}

fn group_menu_items(ui: &mut Ui, paths: &[String], names: &[String], any_grouped: bool, actions: &mut Vec<Action>) {
    let what = match paths.len() {
        1 => String::new(),
        n => format!(" {n} files"),
    };
    ui.menu_button(format!("Move{what} to group"), |ui| {
        for n in names {
            if ui.button(n).clicked() {
                actions.push(Action::EditGroups(GroupEdit::Assign { paths: paths.to_vec(), group: Some(n.clone()) }));
                actions.push(Action::SetFilePicks(Vec::new()));
                ui.close();
            }
        }
        if !names.is_empty() {
            ui.separator();
        }
        if ui.button("New group…").clicked() {
            actions.push(new_group_dialog(paths.to_vec(), names));
            ui.close();
        }
    });
    if ui.add_enabled(any_grouped, egui::Button::new(format!("Remove{what} from group"))).clicked() {
        actions.push(Action::EditGroups(GroupEdit::Assign { paths: paths.to_vec(), group: None }));
        actions.push(Action::SetFilePicks(Vec::new()));
        ui.close();
    }
}

fn new_group_dialog(paths: Vec<String>, names: &[String]) -> Action {
    Action::Dialog(Dialog::NewGroup { paths, name: String::new(), suggestions: names.to_vec() })
}

fn rules_dialog(tab: &RepoTab) -> Action {
    let text = tab.snapshot.as_ref().and_then(|s| s.group_rules.clone()).unwrap_or_default();
    Action::Dialog(Dialog::GroupRules { text })
}

/// The "Group" menu above the lists: acts on the picked files (or the selected one).
fn group_toolbar(ui: &mut Ui, tab: &RepoTab, names: &[String], actions: &mut Vec<Action>) {
    let mut paths = picked_in_order(&tab.file_picks.picked, &tab.change_order);
    if paths.is_empty()
        && let Some(sel) = &tab.selected_change
        && tab.change_order.contains(&sel.path)
    {
        paths.push(sel.path.clone());
    }
    // whether a file is grouped is not known here; "Remove" on an ungrouped file changes nothing
    let any_grouped = !paths.is_empty();
    let r = ui.menu_button(format!("{}  Group", icon::STACK), |ui| {
        if paths.is_empty() {
            ui.weak("Click files to choose them (Ctrl/Shift+click for several)");
        } else {
            group_menu_items(ui, &paths, names, any_grouped, actions);
        }
        ui.separator();
        if ui.button("New empty group…").clicked() {
            actions.push(new_group_dialog(Vec::new(), names));
            ui.close();
        }
        if ui.button(format!("Edit rules ({GROUP_RULES_FILE})…")).clicked() {
            actions.push(rules_dialog(tab));
            ui.close();
        }
        if !tab.file_picks.picked.is_empty() && ui.button("Clear selection").clicked() {
            actions.push(Action::SetFilePicks(Vec::new()));
            ui.close();
        }
    });
    let n = tab.file_picks.picked.len();
    r.response.on_hover_text(if n > 1 {
        format!("Group the {n} chosen files (or drag them onto a group)")
    } else {
        "Group files: Ctrl/Shift+click to choose several, then drag them onto a group or use this menu".into()
    });
}

/// Ctrl+A picks every file, Escape picks none (while no text field has focus).
fn pick_keys(ui: &Ui, tab: &RepoTab, actions: &mut Vec<Action>) {
    if ui.memory(|m| m.focused().is_some()) || !ui.ui_contains_pointer() {
        return;
    }
    let (all, none) =
        ui.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::A), i.key_pressed(egui::Key::Escape)));
    if all {
        actions.push(Action::SetFilePicks(tab.change_order.clone()));
    } else if none && !tab.file_picks.picked.is_empty() {
        actions.push(Action::SetFilePicks(Vec::new()));
    }
}

/// While files are dragged, says how many next to the pointer.
fn drag_label(ui: &Ui) {
    let Some(files) = egui::DragAndDrop::payload::<DraggedFiles>(ui.ctx()) else { return };
    let Some(pos) = ui.ctx().pointer_latest_pos() else { return };
    let text = match files.0.as_slice() {
        [one] => split_path(one).1.to_string(),
        many => format!("{} files", many.len()),
    };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dragged_files")));
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(13.0), ui.visuals().strong_text_color());
    let rect = egui::Rect::from_min_size(pos + egui::vec2(14.0, 8.0), galley.size()).expand(5.0);
    painter.rect_filled(rect, 4.0, ui.visuals().window_fill);
    painter.rect_stroke(rect, 4.0, ui.visuals().window_stroke, egui::StrokeKind::Inside);
    painter.galley(rect.min + egui::vec2(5.0, 5.0), galley, egui::Color32::PLACEHOLDER);
}

/// Makes `rect` a place to drop dragged files: they go into `group` (or into no group).
fn drop_zone(ui: &mut Ui, rect: egui::Rect, id: egui::Id, group: Option<&str>, actions: &mut Vec<Action>) {
    if !egui::DragAndDrop::has_payload_of_type::<DraggedFiles>(ui.ctx()) {
        return;
    }
    let rect = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), rect.y_range());
    let r = ui.interact(rect, id, egui::Sense::hover());
    if r.dnd_hover_payload::<DraggedFiles>().is_some() {
        let color = ui.visuals().selection.stroke.color;
        ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.5, color), egui::StrokeKind::Inside);
    }
    if let Some(files) = r.dnd_release_payload::<DraggedFiles>() {
        actions.push(Action::EditGroups(GroupEdit::Assign { paths: files.0.clone(), group: group.map(Into::into) }));
        actions.push(Action::SetFilePicks(Vec::new()));
    }
}

/// One file row. With `draggable`, it can be dragged onto a group; `tag` marks it staged.
fn entry_row(
    ui: &mut Ui,
    e: &StatusEntry,
    selected: bool,
    show_dir: bool,
    draggable: bool,
    tag: bool,
) -> egui::Response {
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
            job.append(&format!("  ← {old}"), 0.0, egui::TextFormat::simple(font.clone(), weak));
        }
        if tag {
            let mut f = egui::TextFormat::simple(egui::FontId::proportional(font.size * 0.85), weak);
            f.italics = true;
            job.append("  staged", 0.0, f);
        }
        let mut b = egui::Button::selectable(selected, job).truncate();
        if draggable {
            b = b.sense(egui::Sense::click_and_drag());
        }
        ui.add(b).on_hover_text(&e.path)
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
    /// Change groups are on: files can be picked, dragged and moved between groups.
    groups: Option<&'a GroupCtx<'a>>,
    /// The order files are shown in (for the picked files' order).
    order: &'a [String],
    /// Mark staged rows (in a group, where staged and unstaged files share one list).
    tag_staged: bool,
    /// Tells the folder ids of this list apart from other lists with the same `staged`.
    salt: &'a str,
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
                        .id_salt(("changes_dir", self.salt, self.staged, path.as_str()))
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
        if let Some(g) = self.groups {
            ui.separator();
            let paths: Vec<String> = files.iter().map(|&i| self.entries[i].path.clone()).collect();
            g.menu_items(ui, &paths, actions);
        }
        ui.separator();
        if ui.button("Copy path").clicked() {
            actions.push(Action::Copy(path.to_string()));
            ui.close();
        }
    }

    fn file(&self, ui: &mut Ui, e: &StatusEntry, show_dir: bool, actions: &mut Vec<Action>) {
        let staged = self.staged;
        let picked = self.groups.is_some_and(|g| g.picked.contains(&e.path));
        let selected = self.selected == Some((e.path.as_str(), staged)) || picked;
        let r = entry_row(ui, e, selected, show_dir, self.groups.is_some(), self.tag_staged && staged);
        let paths = op_paths([e], staged);
        if r.clicked() {
            if self.groups.is_some() {
                let m = ui.input(|i| i.modifiers);
                actions.push(Action::PickFile { path: e.path.clone(), ctrl: m.command, shift: m.shift });
                if !m.command && !m.shift {
                    actions.push(Action::SelectChange { path: e.path.clone(), staged });
                }
            } else {
                actions.push(Action::SelectChange { path: e.path.clone(), staged });
            }
        }
        if let Some(g) = self.groups {
            r.dnd_set_drag_payload(DraggedFiles(targets(g.picked, self.order, &e.path)));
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
            if let Some(g) = self.groups {
                ui.separator();
                g.menu_items(ui, &targets(g.picked, self.order, &e.path), actions);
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
}

fn file_lists(
    ui: &mut Ui,
    tab: &RepoTab,
    tree: bool,
    double_click: FileDoubleClick,
    groups: Option<&GroupCtx>,
    actions: &mut Vec<Action>,
) {
    let Some(snap) = &tab.snapshot else {
        ui.spinner();
        return;
    };
    let status = &snap.status;
    let sel = tab.selected_change.as_ref().map(|s| (s.path.as_str(), s.staged));
    let order = tab.change_order.as_slice();
    let merging = snap.state == RepoState::Merging;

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

    if let Some(g) = groups {
        for group in &g.grouped.groups {
            group_section(ui, tab, group, g, tree, double_click, merging, actions);
        }
        if !g.grouped.groups.is_empty() {
            ui.separator();
        }
        ungrouped_lists(ui, g, sel, tree, double_click, order, actions);
        if status.is_clean() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| ui.weak("Working tree clean"));
        }
        return;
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
    let list = |entries, staged| EntryList {
        entries,
        staged,
        selected: sel,
        double_click,
        groups: None,
        order,
        tag_staged: false,
        salt: "",
    };
    list(&status.unstaged, false).show(ui, tree, actions);
    ui.separator();

    section_header(ui, "Staged", status.staged.len(), |ui| {
        if !status.staged.is_empty() && ui.small_button("Unstage all").clicked() {
            actions.push(Action::Run(Op::UnstageAll));
        }
    });
    list(&status.staged, true).show(ui, tree, actions);
    if status.is_clean() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| ui.weak("Working tree clean"));
    }
}

/// The files in no group, as Unstaged and Staged lists; dropping files here takes them out of
/// their group.
fn ungrouped_lists(
    ui: &mut Ui,
    g: &GroupCtx,
    sel: Option<(&str, bool)>,
    tree: bool,
    double_click: FileDoubleClick,
    order: &[String],
    actions: &mut Vec<Action>,
) {
    let (unstaged, staged) = (&g.grouped.unstaged, &g.grouped.staged);
    let titled = !g.grouped.groups.is_empty();
    let list = |entries, staged| EntryList {
        entries,
        staged,
        selected: sel,
        double_click,
        groups: Some(g),
        order,
        tag_staged: false,
        salt: "ungrouped",
    };
    let r = ui.scope(|ui| {
        let title = if titled { "Unstaged, no group" } else { "Unstaged" };
        section_header(ui, title, unstaged.len(), |ui| {
            if !unstaged.is_empty() {
                if ui.small_button("Stage all").on_hover_text("Stage the files listed here").clicked() {
                    actions.push(Action::Run(Op::Stage { paths: op_paths(unstaged, false) }));
                }
                if ui.small_button("Discard all").clicked() {
                    let paths = op_paths(unstaged, false);
                    let what = format!("Discard all unstaged changes in {} file(s)", paths.len());
                    actions.push(discard_dialog("Discard all changes", &what, paths));
                }
            }
        });
        list(unstaged, false).show(ui, tree, actions);
    });
    drop_zone(ui, r.response.rect, ui.make_persistent_id("drop_ungrouped_unstaged"), None, actions);
    ui.separator();
    let r = ui.scope(|ui| {
        let title = if titled { "Staged, no group" } else { "Staged" };
        section_header(ui, title, staged.len(), |ui| {
            if !staged.is_empty()
                && ui.small_button("Unstage all").on_hover_text("Unstage the files listed here").clicked()
            {
                actions.push(Action::Run(Op::Unstage { paths: op_paths(staged, true) }));
            }
        });
        list(staged, true).show(ui, tree, actions);
    });
    drop_zone(ui, r.response.rect, ui.make_persistent_id("drop_ungrouped_staged"), None, actions);
}

/// A change group: a collapsible header with its commands, and its files (unstaged, then staged).
#[allow(clippy::too_many_arguments)]
fn group_section(
    ui: &mut Ui,
    tab: &RepoTab,
    group: &Group,
    g: &GroupCtx,
    tree: bool,
    double_click: FileDoubleClick,
    merging: bool,
    actions: &mut Vec<Action>,
) {
    let id = ui.make_persistent_id(("change_group", group.name.as_str()));
    let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, !group.is_empty());
    let sel = tab.selected_change.as_ref().map(|s| (s.path.as_str(), s.staged));
    let order = tab.change_order.as_slice();
    let targeted = tab.commit_group.as_deref() == Some(group.name.as_str());
    let (_, header, body) = state
        .show_header(ui, |ui| {
            let mut title = theme::section_title(format!("{}  {}", group.name, group.len()));
            if targeted {
                title = title.color(ui.visuals().selection.stroke.color);
            }
            let r = ui.add(egui::Label::new(title).sense(egui::Sense::click()));
            r.context_menu(|ui| group_menu(ui, tab, group, merging, actions));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !group.is_empty() {
                    let b = ui.add_enabled(!merging, egui::Button::new("Commit…").small().selected(targeted));
                    let b = b
                        .on_hover_text("Commit this group: the commit box below commits all changes in its files")
                        .on_disabled_hover_text("Git cannot commit only some files during a merge");
                    if b.clicked() {
                        actions.push(Action::CommitTarget(Some(group.name.clone())));
                    }
                }
                if group.has_rules {
                    let on = group.auto;
                    let b = ui.add(egui::Button::new(RichText::new(icon::MAGIC_WAND).small()).small().selected(on));
                    let b = b.on_hover_text(if on {
                        format!("Files are added by the rules in {GROUP_RULES_FILE}. Click to stop that.")
                    } else {
                        format!("The rules in {GROUP_RULES_FILE} are off for this group. Click to turn them on.")
                    });
                    if b.clicked() {
                        actions.push(Action::EditGroups(GroupEdit::SetAuto { group: group.name.clone(), on: !on }));
                    }
                }
            });
        })
        .body(|ui| {
            if group.is_empty() {
                ui.weak("Drag files here, or use Move to group in their menu");
                return;
            }
            let list = |entries, staged| EntryList {
                entries,
                staged,
                selected: sel,
                double_click,
                groups: Some(g),
                order,
                tag_staged: true,
                salt: &group.name,
            };
            list(&group.unstaged, false).show(ui, tree, actions);
            list(&group.staged, true).show(ui, tree, actions);
        });
    let mut rect = header.response.rect;
    if let Some(b) = body {
        rect = rect.union(b.response.rect);
    }
    drop_zone(ui, rect, id.with("drop"), Some(&group.name), actions);
}

/// The right-click menu of a group's header.
fn group_menu(ui: &mut Ui, tab: &RepoTab, group: &Group, merging: bool, actions: &mut Vec<Action>) {
    if ui.add_enabled(!merging && !group.is_empty(), egui::Button::new("Commit this group…")).clicked() {
        actions.push(Action::CommitTarget(Some(group.name.clone())));
        ui.close();
    }
    if !group.unstaged.is_empty() && ui.button("Stage all in group").clicked() {
        actions.push(Action::Run(Op::Stage { paths: op_paths(&group.unstaged, false) }));
        ui.close();
    }
    if !group.staged.is_empty() && ui.button("Unstage all in group").clicked() {
        actions.push(Action::Run(Op::Unstage { paths: op_paths(&group.staged, true) }));
        ui.close();
    }
    if !group.unstaged.is_empty() && ui.button("Discard group's unstaged changes…").clicked() {
        let paths = op_paths(&group.unstaged, false);
        let what = format!("Discard the unstaged changes in {} file(s) of {}", paths.len(), group.name);
        actions.push(discard_dialog("Discard group changes", &what, paths));
        ui.close();
    }
    ui.separator();
    let manual_only = format!("This group comes from {GROUP_RULES_FILE}: change it there");
    let rename = ui.add_enabled(group.manual && !group.has_rules, egui::Button::new("Rename…"));
    if rename.on_disabled_hover_text(&manual_only).clicked() {
        actions.push(Action::Dialog(Dialog::RenameGroup { old: group.name.clone(), new: group.name.clone() }));
        ui.close();
    }
    let delete = ui.add_enabled(group.manual, egui::Button::new("Delete group"));
    let delete = delete.on_hover_text("The group goes; its files stay, in no group (or where the rules put them)");
    if delete.on_disabled_hover_text(&manual_only).clicked() {
        actions.push(Action::EditGroups(GroupEdit::Delete(group.name.clone())));
        if tab.commit_group.as_deref() == Some(group.name.as_str()) {
            actions.push(Action::CommitTarget(None));
        }
        ui.close();
    }
    if group.has_rules {
        let mut on = group.auto;
        if ui.checkbox(&mut on, "Add files by rules").changed() {
            actions.push(Action::EditGroups(GroupEdit::SetAuto { group: group.name.clone(), on }));
        }
    }
    if ui.button(format!("Edit rules ({GROUP_RULES_FILE})…")).clicked() {
        actions.push(rules_dialog(tab));
        ui.close();
    }
}

/// What the commit button commits, with change groups on: one group, or the staged files.
fn commit_target_picker<'a>(
    ui: &mut Ui,
    tab: &RepoTab,
    grouped: &'a Grouped,
    merging: bool,
    actions: &mut Vec<Action>,
) -> Option<&'a Group> {
    let target = if merging { None } else { tab.commit_group.as_deref().and_then(|n| grouped.group(n)) };
    let choices: Vec<&Group> = grouped.groups.iter().filter(|g| !g.is_empty()).collect();
    if choices.is_empty() && target.is_none() {
        return None;
    }
    ui.horizontal(|ui| {
        ui.label("Commit");
        let text = target.map(|g| g.name.clone()).unwrap_or_else(|| "Staged files".into());
        ui.add_enabled_ui(!merging, |ui| {
            egui::ComboBox::from_id_salt("commit_target")
                .selected_text(text)
                .width(ui.available_width() - 8.0)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(target.is_none(), "Staged files").clicked() {
                        actions.push(Action::CommitTarget(None));
                    }
                    for g in &choices {
                        let label = format!("{}  ({} file{})", g.name, g.len(), if g.len() == 1 { "" } else { "s" });
                        if ui.selectable_label(target.is_some_and(|t| t.name == g.name), label).clicked() {
                            actions.push(Action::CommitTarget(Some(g.name.clone())));
                        }
                    }
                })
                .response
                .on_hover_text("Commit the staged files, or all changes (staged or not) in one group's files");
        })
        .response
        .on_disabled_hover_text("Git cannot commit only some files during a merge");
    });
    target
}

/// What the commit button does: continue a merge (with no message), or commit the staged files or
/// the `target` group.
fn commit_action(message: &str, amend: bool, signoff: bool, merging: bool, target: Option<&Group>) -> Action {
    if merging && message.trim().is_empty() {
        return Action::Run(Op::Continue);
    }
    Action::Run(Op::Commit {
        message: message.to_string(),
        amend,
        signoff,
        allow_empty: false,
        only: if merging { Vec::new() } else { target.map(Group::commit_paths).unwrap_or_default() },
    })
}

fn commit_box(ui: &mut Ui, tab: &mut RepoTab, grouped: Option<&Grouped>, actions: &mut Vec<Action>) {
    let Some(snap) = &tab.snapshot else { return };
    let merging = snap.state == RepoState::Merging;
    let has_conflicts = !snap.status.conflicted.is_empty();
    let staged = !snap.status.staged.is_empty();
    let unborn = snap.head.unborn;
    ui.add_space(4.0);
    let target = grouped.and_then(|g| commit_target_picker(ui, tab, g, merging, actions));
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
        ("Commit merge".to_string(), !has_conflicts)
    } else if let Some(g) = target {
        let n = g.len();
        let files = format!("{n} file{}", if n == 1 { "" } else { "s" });
        if tab.amend {
            (format!("Amend last commit with {} ({files})", g.name), !msg_empty && n > 0)
        } else {
            (format!("Commit {} ({files})", g.name), !msg_empty && n > 0)
        }
    } else if tab.amend {
        ("Amend last commit".to_string(), !msg_empty)
    } else {
        ("Commit".to_string(), staged && !msg_empty)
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
        actions.push(commit_action(&tab.commit_msg, tab.amend, tab.signoff, merging, target));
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
                        groups: None,
                        order: &[],
                        tag_staged: false,
                        salt: "",
                    }
                    .show(ui, tree, &mut actions);
                });
                out.textures_delta.clear();
                assert!(actions.is_empty());
            }
        }
    }

    fn grouped() -> Grouped {
        let rules = change_groups::parse_rules("[Web]\nweb/\n");
        let mut wt = WorktreeGroups::default();
        wt.assign(&["db/schema.sql".into()], Some("DB"));
        wt.add_group("Empty");
        let status = gitout_core::model::WorkingStatus {
            unstaged: vec![entry("web/a.ts", None), entry("db/schema.sql", None), entry("README.md", None)],
            staged: vec![entry("web/a.ts", None), entry("web/new.ts", Some("web/old.ts")), entry("x.rs", None)],
            conflicted: vec![],
        };
        change_groups::group(&status, &rules, &wt)
    }

    #[test]
    fn group_lists_render_without_actions() {
        let g = grouped();
        let order = display_order(&g);
        assert_eq!(order, ["db/schema.sql", "web/a.ts", "web/new.ts", "README.md", "x.rs"]);
        let picked: BTreeSet<String> = ["web/a.ts".to_string(), "README.md".to_string()].into();
        let names = menu_names(&g, &["Docs".into(), "DB".into()]);
        assert_eq!(names, ["DB", "Empty", "Web", "Docs"]);
        let gc = GroupCtx { grouped: &g, picked: &picked, names: &names };
        let ctx = egui::Context::default();
        for tree in [false, true] {
            let mut actions = Vec::new();
            let mut out = ctx.run_ui(Default::default(), |ui| {
                for group in &g.groups {
                    for (entries, staged) in [(&group.unstaged, false), (&group.staged, true)] {
                        EntryList {
                            entries,
                            staged,
                            selected: None,
                            double_click: FileDoubleClick::default(),
                            groups: Some(&gc),
                            order: &order,
                            tag_staged: true,
                            salt: &group.name,
                        }
                        .show(ui, tree, &mut actions);
                    }
                }
                ungrouped_lists(ui, &gc, None, tree, FileDoubleClick::default(), &order, &mut actions);
            });
            out.textures_delta.clear();
            assert!(actions.is_empty(), "{actions:?}");
        }
        assert_eq!(gc.group_of("web/new.ts"), Some("Web"));
        assert_eq!(gc.group_of("README.md"), None);
    }

    #[test]
    fn group_commands_act_on_the_picked_files() {
        let order: Vec<String> = ["a", "b", "c"].map(String::from).into();
        let picked: BTreeSet<String> = ["c".to_string(), "a".to_string()].into();
        assert_eq!(targets(&picked, &order, "a"), ["a", "c"], "a picked file: all the picked ones");
        assert_eq!(targets(&picked, &order, "b"), ["b"], "another file: just that one");
    }

    #[test]
    fn commit_button_commits_the_target_group() {
        let g = grouped();
        let web = g.group("Web").unwrap();
        match commit_action("msg", false, true, false, Some(web)) {
            Action::Run(Op::Commit { message, amend: false, signoff: true, only, .. }) => {
                assert_eq!(message, "msg");
                assert_eq!(only, ["web/a.ts", "web/new.ts", "web/old.ts"], "with a staged rename's old path");
            }
            other => panic!("{other:?}"),
        }
        match commit_action("msg", true, false, false, None) {
            Action::Run(Op::Commit { amend: true, only, .. }) => assert!(only.is_empty(), "staged files"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(commit_action(" ", false, false, true, Some(web)), Action::Run(Op::Continue)));
        match commit_action("merge", false, false, true, Some(web)) {
            Action::Run(Op::Commit { only, .. }) => assert!(only.is_empty(), "never a partial commit in a merge"),
            other => panic!("{other:?}"),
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
