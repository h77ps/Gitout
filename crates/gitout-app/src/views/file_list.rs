//! The list of files a commit (or a comparison) changed: flat, with full paths, or as a folder tree whose
//! folders can be collapsed. Used by History's commit details and by Compare.

use egui::{RichText, Ui};
use egui_phosphor::regular as icon;

use crate::file_tree::{self, Node};
use crate::theme;
use crate::worker::DiffData;

/// What the file list asks of its caller.
pub struct FileList<'a> {
    /// Tells the egui state of one list (the open folders) from another's.
    pub salt: &'a str,
    pub files: &'a [DiffData],
    pub selected: &'a mut usize,
    /// Tree, or a flat list; kept in the settings.
    pub tree: &'a mut bool,
}

impl FileList<'_> {
    /// The heading row (`title`, the List/Tree switch and, as a tree, Expand all and Collapse all), then the
    /// files. `menu` fills a file's right-click menu.
    pub fn show(self, ui: &mut Ui, title: &str, title_hover: Option<&str>, mut menu: impl FnMut(&mut Ui, &DiffData)) {
        let mut force_open = None;
        ui.horizontal(|ui| {
            let r = ui.strong(title);
            if let Some(h) = title_hover {
                r.on_hover_text(h);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if *self.tree {
                    if ui
                        .add(theme::tool_button(icon::ARROWS_IN_LINE_VERTICAL, "").small())
                        .on_hover_text("Collapse all folders")
                        .clicked()
                    {
                        force_open = Some(false);
                    }
                    if ui
                        .add(theme::tool_button(icon::ARROWS_OUT_LINE_VERTICAL, "").small())
                        .on_hover_text("Expand all folders")
                        .clicked()
                    {
                        force_open = Some(true);
                    }
                    ui.add_space(6.0);
                }
                ui.selectable_value(self.tree, true, icon::TREE_VIEW).on_hover_text("Files grouped by folder");
                ui.selectable_value(self.tree, false, icon::LIST_BULLETS).on_hover_text("Flat list of files");
            });
        });
        if *self.tree {
            let nodes = file_tree::build(self.files.iter().map(|f| f.diff.path.as_str()));
            nodes_ui(ui, self.salt, &nodes, self.files, self.selected, force_open, &mut menu);
        } else {
            for (i, f) in self.files.iter().enumerate() {
                file_row(ui, f, i, self.selected, f.diff.path.as_str(), &mut menu);
            }
        }
    }
}

fn nodes_ui(
    ui: &mut Ui,
    salt: &str,
    nodes: &[Node],
    files: &[DiffData],
    selected: &mut usize,
    force_open: Option<bool>,
    menu: &mut impl FnMut(&mut Ui, &DiffData),
) {
    for n in nodes {
        match n {
            Node::File { index, name } => file_row(ui, &files[*index], *index, selected, name, menu),
            Node::Dir { name, path, children, files: under } => {
                let header = RichText::new(format!("{}  {name}", icon::FOLDER_SIMPLE));
                // keyed by the folder's path, so a folder closed in one commit stays closed in the next
                egui::CollapsingHeader::new(header)
                    .id_salt(("file_list_dir", salt, path.as_str()))
                    .default_open(true)
                    .open(force_open)
                    .show(ui, |ui| nodes_ui(ui, salt, children, files, selected, force_open, menu))
                    .header_response
                    .on_hover_text(format!("{path}/ ({} file(s))", under.len()));
            }
        }
    }
}

fn file_row(
    ui: &mut Ui,
    f: &DiffData,
    i: usize,
    selected: &mut usize,
    label: &str,
    menu: &mut impl FnMut(&mut Ui, &DiffData),
) {
    let (a, r) = f.diff.added_removed();
    let r = ui.horizontal(|ui| {
        theme::kind_badge(ui, f.diff.kind);
        let resp = ui.add(egui::Button::selectable(*selected == i, label).truncate());
        ui.weak(format!("+{a} -{r}"));
        resp
    });
    let resp = if label == f.diff.path { r.inner } else { r.inner.on_hover_text(&f.diff.path) };
    if resp.clicked() {
        *selected = i;
    }
    resp.context_menu(|ui| menu(ui, f));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use gitout_core::model::{ChangeKind, FileDiff};

    fn files(paths: &[&str]) -> Vec<DiffData> {
        paths
            .iter()
            .map(|p| {
                let diff = FileDiff {
                    path: p.to_string(),
                    old_path: None,
                    kind: ChangeKind::Modified,
                    binary: false,
                    hunks: Vec::new(),
                    truncated: false,
                };
                DiffData::new(diff, None)
            })
            .collect()
    }

    struct State {
        files: Vec<DiffData>,
        selected: usize,
        tree: bool,
    }

    fn harness(tree: bool) -> Harness<'static, State> {
        let state =
            State { files: files(&["README.md", "src/main.rs", "src/ui/view.rs", "web/app.js"]), selected: 0, tree };
        Harness::builder().with_context_setup(theme::install).build_ui_state(
            |ui, s: &mut State| {
                FileList { salt: "test", files: &s.files, selected: &mut s.selected, tree: &mut s.tree }.show(
                    ui,
                    "4 file(s) changed",
                    None,
                    |_, _| {},
                );
            },
            state,
        )
    }

    #[test]
    fn the_flat_list_shows_full_paths() {
        let h = harness(false);
        h.get_by_label("src/ui/view.rs");
        assert!(h.query_by_label("view.rs").is_none());
        assert!(h.query_by_label_contains(icon::FOLDER_SIMPLE).is_none(), "no folders");
    }

    #[test]
    fn the_tree_groups_files_by_folder_and_folders_collapse() {
        let mut h = harness(true);
        h.get_by_label_contains("src");
        h.get_by_label_contains("web");
        h.get_by_label("view.rs");
        h.get_by_label("README.md");
        // clicking a folder closes it; its files go
        h.get_by_label_contains("web").click();
        h.run();
        assert!(h.query_by_label("app.js").is_none(), "web/ collapsed");
        h.get_by_label("main.rs");
        // a file in the tree selects that file
        h.get_by_label("view.rs").click();
        h.run();
        assert_eq!(h.state().selected, 2);
    }

    #[test]
    fn collapse_all_and_expand_all() {
        let mut h = harness(true);
        h.get_by_label(icon::ARROWS_IN_LINE_VERTICAL).click();
        h.run();
        assert!(h.query_by_label("main.rs").is_none() && h.query_by_label("app.js").is_none());
        h.get_by_label("README.md");
        h.get_by_label(icon::ARROWS_OUT_LINE_VERTICAL).click();
        h.run();
        h.get_by_label("view.rs");
        h.get_by_label("app.js");
    }

    #[test]
    fn the_switch_changes_the_layout() {
        let mut h = harness(false);
        h.get_by_label(icon::TREE_VIEW).click();
        h.run();
        assert!(h.state().tree);
        h.get_by_label("view.rs");
        h.get_by_label(icon::LIST_BULLETS).click();
        h.run();
        assert!(!h.state().tree);
        h.get_by_label("src/ui/view.rs");
    }
}
