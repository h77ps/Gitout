pub mod changes;
pub mod compare;
pub mod diff;
pub mod difftool;
pub mod file_list;
pub mod history;
pub mod merge;
pub mod rebase;
pub mod reflog;
pub mod repo;
pub mod sidebar;
pub mod sxs;
pub mod terminal;
pub mod text_select;

/// "Open in editor" for the right-click menu of a file or folder; `path` is relative to the
/// working folder.
pub fn open_in_editor_item(ui: &mut egui::Ui, path: &str, actions: &mut Vec<crate::tab::Action>) {
    if ui
        .button("Open in editor")
        .on_hover_text("With the Editor / IDE command set in View → Settings → Editor and tools")
        .clicked()
    {
        actions.push(crate::tab::Action::OpenFileInEditor(path.to_string()));
        ui.close();
    }
}

/// Whether the mouse's back button (the side button under the thumb) was pressed this frame: it does what a
/// Back button on screen does.
pub fn mouse_back(ui: &egui::Ui) -> bool {
    ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1))
}
