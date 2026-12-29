//! The Settings window's contents: a list of pages on the left, the chosen page's settings on the right.

use egui::{RichText, Ui};

use crate::close_worktree::CloseWorktree;
use crate::dialogs::WorktreeMode;
use crate::settings::{FileDoubleClick, PullMode, Settings};
use crate::theme;

/// The pages of the Settings window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    Appearance,
    Changes,
    Diffs,
    History,
    Remotes,
    Worktrees,
    Tools,
    Updates,
    Logging,
}

impl Page {
    pub const ALL: [Page; 9] = [
        Page::Appearance,
        Page::Changes,
        Page::Diffs,
        Page::History,
        Page::Remotes,
        Page::Worktrees,
        Page::Tools,
        Page::Updates,
        Page::Logging,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Appearance => "Appearance",
            Page::Changes => "Changes",
            Page::Diffs => "Diffs",
            Page::History => "History",
            Page::Remotes => "Fetch and pull",
            Page::Worktrees => "Worktrees",
            Page::Tools => "Editor and tools",
            Page::Updates => "Updates",
            Page::Logging => "Log file",
        }
    }

    fn icon(self) -> &'static str {
        use egui_phosphor::regular as icon;
        match self {
            Page::Appearance => icon::PALETTE,
            Page::Changes => icon::FILE_TEXT,
            Page::Diffs => icon::COLUMNS,
            Page::History => icon::GIT_COMMIT,
            Page::Remotes => icon::CLOUD_ARROW_DOWN,
            Page::Worktrees => icon::TREE_STRUCTURE,
            Page::Tools => icon::WRENCH,
            Page::Updates => icon::ARROW_CIRCLE_UP,
            Page::Logging => icon::NOTE,
        }
    }
}

/// What a page asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Register Gitout as git's difftool and mergetool.
    RegisterTools,
    /// Show the folder the log file is in.
    OpenLogFolder,
    /// Ask GitHub for a newer version now.
    CheckUpdates,
}

/// The pages share one size, so the window does not jump when switching.
const PAGE_SIZE: egui::Vec2 = egui::vec2(470.0, 300.0);

/// Draws the window's contents.
pub fn show(ui: &mut Ui, page: &mut Page, s: &mut Settings, requests: &mut Vec<Request>) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(150.0);
            for p in Page::ALL {
                let text = format!("{}  {}", p.icon(), p.label());
                if ui.add(egui::Button::selectable(*page == p, text).min_size(egui::vec2(150.0, 26.0))).clicked() {
                    *page = p;
                }
            }
        });
        ui.separator();
        // narrower on a small screen: the list, the separator and the window's margins take the rest
        let room = theme::dialog_room(ui.ctx()).x - 150.0 - 40.0;
        let size = egui::vec2(PAGE_SIZE.x.min(room).max(200.0), PAGE_SIZE.y);
        ui.vertical(|ui| {
            ui.set_min_size(size);
            ui.set_max_width(size.x);
            ui.label(RichText::new(page.label()).family(theme::semibold()).size(16.0));
            ui.add_space(6.0);
            egui::Grid::new(("settings_page", *page)).num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| match page {
                Page::Appearance => appearance(ui, s),
                Page::Changes => changes(ui, s),
                Page::Diffs => diffs(ui, s),
                Page::History => history(ui, s),
                Page::Remotes => remotes(ui, s),
                Page::Worktrees => worktrees(ui, s),
                Page::Tools => tools(ui, s, requests),
                Page::Updates => updates(ui, s, requests),
                Page::Logging => {}
            });
            if *page == Page::Logging {
                logging(ui, requests);
            }
        });
    });
}

fn combo<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    all: &[T],
    label: fn(T) -> &'static str,
) -> egui::Response {
    egui::ComboBox::from_id_salt(id)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for &m in all {
                ui.selectable_value(value, m, label(m));
            }
        })
        .response
}

fn appearance(ui: &mut Ui, s: &mut Settings) {
    ui.label("Theme");
    ui.horizontal(|ui| {
        ui.radio_value(&mut s.dark, true, "Dark");
        ui.radio_value(&mut s.dark, false, "Light");
    });
    ui.end_row();
    ui.label("UI scale");
    // applied when the drag ends: rescaling while dragging moves the slider under the pointer
    let id = egui::Id::unique("settings_zoom_edit");
    let mut zoom: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(s.zoom);
    let r = ui.add(egui::Slider::new(&mut zoom, 0.6..=2.5).step_by(0.05));
    if r.dragged() {
        ui.data_mut(|d| d.insert_temp(id, zoom));
    } else {
        if r.drag_stopped() || r.changed() {
            s.zoom = zoom;
        }
        ui.data_mut(|d| d.remove::<f32>(id));
    }
    ui.end_row();
    ui.label("Syntax highlighting");
    ui.checkbox(&mut s.highlight, "").on_hover_text("Colour code in diffs and the diff and merge tools");
    ui.end_row();
}

fn changes(ui: &mut Ui, s: &mut Settings) {
    ui.label("Show files as");
    ui.horizontal(|ui| {
        ui.radio_value(&mut s.changes_tree, false, "List");
        ui.radio_value(&mut s.changes_tree, true, "Tree");
    });
    ui.end_row();
    ui.label("Double-click a file");
    combo(ui, "file_double_click", &mut s.file_double_click, &FileDoubleClick::ALL, FileDoubleClick::label);
    ui.end_row();
    ui.label("Change groups");
    ui.checkbox(&mut s.change_groups, "")
        .on_hover_text("Sort changes into named groups (by hand or by path rules) and commit one group at a time");
    ui.end_row();
}

fn diffs(ui: &mut Ui, s: &mut Settings) {
    ui.label("Layout");
    ui.horizontal(|ui| {
        ui.radio_value(&mut s.diff_side_by_side, false, "Unified");
        ui.radio_value(&mut s.diff_side_by_side, true, "Side by side");
    });
    ui.end_row();
    ui.label("Wrap long lines");
    ui.checkbox(&mut s.diff_wrap, "").on_hover_text("Otherwise long lines scroll sideways");
    ui.end_row();
    ui.label("Context lines");
    ui.add(egui::Slider::new(&mut s.context_lines, 0..=20)).on_hover_text("Unchanged lines shown around each change");
    ui.end_row();
}

fn history(ui: &mut Ui, s: &mut Settings) {
    ui.label("Show");
    ui.vertical(|ui| {
        ui.radio_value(&mut s.history_head_only, true, "The current branch")
            .on_hover_text("And its remote branch (e.g. origin/main) while remote branches are shown");
        ui.radio_value(&mut s.history_head_only, false, "All branches");
    });
    ui.end_row();
    ui.label("Remote branches");
    ui.checkbox(&mut s.history_remotes, "").on_hover_text("Include remote branches, their commits and labels");
    ui.end_row();
    ui.label("A commit's files");
    ui.horizontal(|ui| {
        ui.radio_value(&mut s.commit_files_tree, false, "List");
        ui.radio_value(&mut s.commit_files_tree, true, "Tree");
    })
    .response
    .on_hover_text("In a commit's details and in Compare; also switched above the list");
    ui.end_row();
    ui.label("Commits loaded");
    ui.add(egui::DragValue::new(&mut s.log_limit).range(100..=200_000).speed(100))
        .on_hover_text("More are loaded when you scroll to the end");
    ui.end_row();
}

fn remotes(ui: &mut Ui, s: &mut Settings) {
    ui.label("Pull");
    combo(ui, "pull_mode", &mut s.pull_mode, &PullMode::ALL, PullMode::label).on_hover_text(
        "How the Pull button brings in new commits: Rebase replays your local commits on top \
         (git pull --rebase), Merge makes a merge commit when both sides have commits \
         (git pull --no-rebase). Right-click Pull for the other one.",
    );
    ui.end_row();
    ui.label("Prune on fetch");
    ui.checkbox(&mut s.fetch_prune, "").on_hover_text("Drop remote branches that were deleted on the remote");
    ui.end_row();
}

fn worktrees(ui: &mut Ui, s: &mut Settings) {
    ui.label("New worktrees start with");
    combo(ui, "worktree_mode", &mut s.worktree_mode, &WorktreeMode::ALL, WorktreeMode::label)
        .on_hover_text("The Add worktree dialog also remembers the one you used last");
    ui.end_row();
    ui.label("Closing a worktree's tab");
    combo(ui, "close_worktree", &mut s.close_worktree, &CloseWorktree::ALL, CloseWorktree::label).on_hover_text(
        "Closing the tab of a linked worktree can remove the worktree too (its branch stays). \
         Ask, or the answer you told it to remember; a worktree with changes always asks.",
    );
    ui.end_row();
}

fn updates(ui: &mut Ui, s: &mut Settings, requests: &mut Vec<Request>) {
    ui.label("Check when Gitout starts");
    ui.checkbox(&mut s.check_updates, "").on_hover_text(
        "Ask GitHub whether a newer version of Gitout was released, and offer to install it. \
         Only the version number is fetched; nothing about you or your repositories is sent.",
    );
    ui.end_row();
    if !s.skipped_version.is_empty() {
        ui.label("Skipped version");
        ui.horizontal(|ui| {
            ui.label(&s.skipped_version);
            if ui.button("Offer it again").on_hover_text("The next check on startup offers it").clicked() {
                s.skipped_version.clear();
            }
        });
        ui.end_row();
    }
    ui.label(format!("This is Gitout {}", crate::update::current()));
    if ui.button("Check now").clicked() {
        requests.push(Request::CheckUpdates);
    }
    ui.end_row();
}

fn tools(ui: &mut Ui, s: &mut Settings, requests: &mut Vec<Request>) {
    let field = |ui: &mut Ui, value: &mut String, hint: &str| {
        let width = ui.available_width().clamp(120.0, 240.0);
        ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(width))
    };
    ui.label("Editor / IDE");
    field(ui, &mut s.editor, crate::editor::DEFAULT).on_hover_text(
        "Command that opens a folder or a file, e.g. code, zed, idea, subl, or a full path. Used by \
         Open in editor (the toolbar, and right-click on a file). The folder or file is added at \
         the end, or where you write {path}. Leave empty for VS Code.",
    );
    ui.end_row();
    ui.label("External diff tool");
    field(ui, &mut s.diff_tool, "from git config (diff.tool)")
        .on_hover_text("A git difftool name, e.g. meld, kdiff3, vscode, bc. Leave empty to use git's diff.tool.");
    ui.end_row();
    ui.label("External merge tool");
    field(ui, &mut s.merge_tool, "from git config (merge.tool)")
        .on_hover_text("A git mergetool name, e.g. meld, kdiff3, vscode, bc. Leave empty to use git's merge.tool.");
    ui.end_row();
    ui.label("Git from a terminal");
    if ui
        .add(egui::Button::new("Use Gitout as git's diff and merge tool…").wrap())
        .on_hover_text("Lets `git difftool` and `git mergetool` open Gitout's own tools")
        .clicked()
    {
        requests.push(Request::RegisterTools);
    }
    ui.end_row();
}

fn logging(ui: &mut Ui, requests: &mut Vec<Request>) {
    let Some(dir) = crate::logging::dir() else {
        ui.weak("There is no folder to keep a log file in.");
        return;
    };
    ui.add(egui::Label::new("Gitout keeps a log of the git commands it runs and of any errors, in:").wrap());
    ui.add(
        egui::Label::new(RichText::new(dir.join(crate::logging::FILE_NAME).display().to_string()).monospace()).wrap(),
    );
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(format!(
                "It is never larger than {} MB: when it is full, its oldest half is dropped.",
                crate::logging::MAX_BYTES / (1024 * 1024)
            ))
            .weak(),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    if ui.button("Show log folder").clicked() {
        requests.push(Request::OpenLogFolder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws the Settings window on `page` and returns its rect.
    fn draw(ctx: &egui::Context, input: &egui::RawInput, page: Page, s: &mut Settings) -> egui::Rect {
        let mut rect = egui::Rect::NOTHING;
        for _ in 0..4 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                let mut p = page;
                let window = egui::Window::new("Settings").resizable(false).collapsible(false);
                let w = theme::fit_window(window, ui.ctx()).show(ui.ctx(), |ui| show(ui, &mut p, s, &mut Vec::new()));
                rect = w.unwrap().response.rect;
            });
            out.textures_delta.clear();
        }
        rect
    }

    #[test]
    fn every_page_draws_without_changing_anything_and_keeps_the_window_size() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let mut sizes = Vec::new();
        for page in Page::ALL {
            let mut s = Settings::default();
            let rect = draw(&ctx, &input, page, &mut s);
            assert!(s == Settings::default(), "{page:?} changed a setting");
            sizes.push((page, rect.size()));
        }
        let first = sizes[0].1;
        for (page, size) in &sizes {
            assert!(
                (size.x - first.x).abs() < 1.0 && (size.y - first.y).abs() < 1.0,
                "{page:?} is {size:?}, not {first:?}"
            );
        }
    }

    #[test]
    fn the_window_fits_a_small_screen() {
        for (size, scale) in [((800.0, 480.0), 1.0), ((1280.0, 720.0), 1.75), ((520.0, 360.0), 1.0)] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::from(size) / scale);
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            for page in Page::ALL {
                let rect = draw(&ctx, &input, page, &mut Settings::default());
                assert!(screen.contains_rect(rect), "{page:?} in {size:?} at {scale}: {rect:?}");
            }
        }
    }
}
