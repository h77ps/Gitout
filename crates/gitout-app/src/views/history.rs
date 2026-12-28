//! Commit history with graph, and the selected commit's details.

use std::collections::BTreeSet;

use egui::{Color32, Painter, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2};
use egui_extras::{Column, TableBuilder};
use gitout_core::Op;
use gitout_core::graph::{GraphRow, Segment};
use gitout_core::model::{CommitInfo, DiffTarget, LogData, RefKind, RefLabel, ResetMode};

use crate::dialogs::Dialog;
use crate::settings::Settings;
use crate::tab::{Action, CommitDetail, RepoTab};
use crate::theme;
use crate::util;
use crate::views::diff::{self, DiffMode};

const LANE_W: f32 = 14.0;
const MAX_LANES: usize = 24;
const ROW_H: f32 = 24.0;

pub fn paint_graph_row(painter: &Painter, rect: Rect, row: &GraphRow, is_head: bool) {
    let x = |c: usize| rect.left() + LANE_W * (c.min(MAX_LANES) as f32 + 0.5);
    let (top, mid, bottom) = (rect.top(), rect.center().y, rect.bottom());
    for l in &row.lines {
        let stroke = Stroke::new(2.0, theme::lane(l.color));
        let (a, b): (Pos2, Pos2) = match l.segment {
            Segment::Full => (pos2(x(l.from), top), pos2(x(l.from), bottom)),
            Segment::Upper => (pos2(x(l.from), top), pos2(x(l.to), mid)),
            Segment::Lower => (pos2(x(l.from), mid), pos2(x(l.to), bottom)),
        };
        if a.x == b.x {
            painter.line_segment([a, b], stroke);
        } else {
            // smooth curve between lanes
            let c1 = pos2(a.x, (a.y + b.y) / 2.0);
            let c2 = pos2(b.x, (a.y + b.y) / 2.0);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [a, c1, c2, b],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
        }
    }
    let c = pos2(x(row.node_col), mid);
    let color = theme::lane(row.node_color);
    if is_head {
        painter.circle(c, 5.0, painter.ctx().global_style().visuals.panel_fill, Stroke::new(2.5, color));
    } else {
        painter.circle_filled(c, 4.5, color);
    }
}

pub fn ref_badge(ui: &mut Ui, label: &RefLabel) {
    let prefix = match label.kind {
        RefKind::LocalBranch => egui_phosphor::regular::GIT_BRANCH,
        RefKind::RemoteBranch => egui_phosphor::regular::CLOUD,
        RefKind::Tag => egui_phosphor::regular::TAG,
        RefKind::Head => egui_phosphor::regular::CROSSHAIR,
    };
    let bg = crate::theme::ref_color(label.kind);
    let text = RichText::new(format!("{prefix} {}", label.name))
        .color(Color32::WHITE)
        .size(11.5)
        .family(crate::theme::semibold());
    // a thin outline keeps the label apart from a selected or striped row behind it
    let outline = if ui.visuals().dark_mode { Color32::from_white_alpha(70) } else { Color32::from_black_alpha(60) };
    egui::Frame::new()
        .fill(bg)
        .stroke((1.0, outline))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(6, 0))
        .show(ui, |ui| {
            ui.label(text);
        });
}

fn commit_menu(ui: &mut Ui, c: &CommitInfo, labels: &[RefLabel], is_head: bool, actions: &mut Vec<Action>) {
    let mut push = |a: Action, ui: &mut Ui| {
        actions.push(a);
        ui.close();
    };
    for l in labels.iter().filter(|l| l.kind == RefKind::LocalBranch && !l.is_head) {
        if ui.button(format!("Checkout {}", l.name)).clicked() {
            push(Action::Checkout(l.name.clone()), ui);
        }
    }
    if ui.button("Checkout this commit (detached)").clicked() {
        push(Action::Checkout(c.id.clone()), ui);
    }
    if ui.button("Compare with HEAD").clicked() {
        push(Action::Compare(c.short_id.clone()), ui);
    }
    if ui.button("Create branch here…").clicked() {
        push(
            Action::Dialog(Dialog::CreateBranch {
                start: Some(c.id.clone()),
                start_label: format!("{} {}", c.short_id, c.summary),
                name: String::new(),
                checkout: true,
            }),
            ui,
        );
    }
    if ui.button("Create tag here…").clicked() {
        push(
            Action::Dialog(Dialog::CreateTag {
                target: c.id.clone(),
                label: c.short_id.clone(),
                name: String::new(),
                message: String::new(),
            }),
            ui,
        );
    }
    ui.separator();
    if ui.button("Merge into current branch…").clicked() {
        push(Action::Dialog(Dialog::Merge { target: c.id.clone(), mode: Default::default() }), ui);
    }
    if ui.button("Rebase current branch onto this…").clicked() {
        push(Action::Dialog(Dialog::Rebase { onto: c.id.clone(), autostash: true }), ui);
    }
    if ui.button("Interactive rebase: edit commits after this…").clicked() {
        push(Action::StartInteractiveRebase { base: Some(c.id.clone()) }, ui);
    }
    if ui.button("Interactive rebase: edit from this commit…").clicked() {
        push(Action::StartInteractiveRebase { base: c.parents.first().cloned() }, ui);
    }
    if ui.button("Cherry-pick").clicked() {
        push(
            Action::Dialog(Dialog::Confirm {
                title: "Cherry-pick".into(),
                message: format!("Apply {} \"{}\" on top of the current branch?", c.short_id, c.summary),
                op: Op::CherryPick { commits: vec![c.id.clone()] },
                danger: false,
            }),
            ui,
        );
    }
    if ui.button("Revert").clicked() {
        push(
            Action::Dialog(Dialog::Confirm {
                title: "Revert commit".into(),
                message: format!("Create a new commit that undoes {} \"{}\"?", c.short_id, c.summary),
                op: Op::Revert { commit: c.id.clone() },
                danger: false,
            }),
            ui,
        );
    }
    if is_head
        && ui
            .button("Uncommit (keep changes staged)…")
            .on_hover_text("Undo this commit: the branch moves back one commit and its changes are staged")
            .clicked()
    {
        push(Action::Uncommit(c.id.clone()), ui);
    }
    if ui.button("Reset current branch to here…").clicked() {
        push(
            Action::Dialog(Dialog::Reset { target: c.id.clone(), label: c.short_id.clone(), mode: ResetMode::Mixed }),
            ui,
        );
    }
    ui.separator();
    if ui.button("Copy SHA").clicked() {
        push(Action::Copy(c.id.clone()), ui);
    }
    if ui.button("Copy message").clicked() {
        push(Action::Copy(c.message.clone()), ui);
    }
}

pub fn show(ui: &mut Ui, tab: &mut RepoTab, settings: &mut Settings, actions: &mut Vec<Action>) {
    egui::Panel::bottom("commit_detail")
        .resizable(true)
        .default_size(ui.available_height() * 0.45)
        .min_size(120.0)
        .show(ui, |ui| {
            // The panel keeps whatever size its content takes, so a commit with more to show would
            // grow it. Drawing the details in a child that does not grow the panel, clipped to the
            // space it has, leaves the size to the user's drag.
            let rect = ui.available_rect_before_wrap();
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(*ui.layout()));
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            detail(&mut child, tab, settings, actions);
            ui.allocate_rect(rect, egui::Sense::hover());
        });
    egui::CentralPanel::no_frame().show(ui, |ui| table(ui, tab, settings, actions));
}

fn table(ui: &mut Ui, tab: &mut RepoTab, settings: &mut Settings, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let following = tab.history_branch.as_deref().map(crate::tab::branch_name);
        if head_toggle(ui, &mut settings.history_head_only, following) && following.is_some() {
            // all branches, or HEAD's history again
            actions.push(Action::FollowBranch(None));
        }
        remote_toggle(ui, &mut settings.history_remotes, settings.history_head_only);
        ui.add(
            egui::TextEdit::singleline(&mut tab.history_filter)
                .hint_text(format!("{}  Search message, author or SHA", egui_phosphor::regular::MAGNIFYING_GLASS))
                .desired_width(320.0),
        );
        if !tab.history_filter.is_empty()
            && ui
                .add(crate::theme::tool_button(egui_phosphor::regular::X, "").small())
                .on_hover_text("Clear search")
                .clicked()
        {
            tab.history_filter.clear();
        }
        if let Some(log) = &tab.log
            && !tab.picked.is_empty()
        {
            ui.separator();
            let order = picked_order(log, &tab.picked);
            ui.label(format!("{} selected", order.len()));
            if order.len() > 1 {
                squash_button(ui, tab.squash_check.as_ref(), log, &order, actions);
            }
            if !order.is_empty() && ui.button(format!("Cherry-pick {}", order.len())).clicked() {
                actions.push(cherry_pick_many(log, order));
            }
            if ui.small_button("Clear").on_hover_text("Clear selection").clicked() {
                tab.picked.clear();
            }
            ui.separator();
        }
        if let Some(log) = &tab.log {
            ui.weak(format!("{} commits{}", log.commits.len(), if log.truncated { "+" } else { "" }));
            if log.truncated && ui.small_button("Load more").clicked() {
                actions.push(Action::LoadMore);
            }
        }
    });
    let Some(log) = &tab.log else {
        ui.spinner();
        return;
    };
    if settings.history_head_only
        && let Some(sel) = &tab.selected_commit
        && !log.commits.iter().any(|c| &c.id == sel)
    {
        // e.g. another branch clicked in the sidebar: its commit is not on HEAD's history
        ui.horizontal(|ui| {
            ui.label(RichText::new(egui_phosphor::regular::INFO).color(theme::WARNING));
            let of = tab.history_branch.as_deref().map(crate::tab::branch_name).unwrap_or("HEAD");
            ui.label(format!("The selected commit is not on the history of {of}."));
            if ui.small_button("Show all branches").clicked() {
                settings.history_head_only = false;
                actions.push(Action::FollowBranch(None));
                tab.scroll_to_selected = true;
            }
        });
    }
    if log.commits.is_empty() {
        ui.centered_and_justified(|ui| ui.weak("No commits yet"));
        return;
    }
    let filtering = !tab.history_filter.trim().is_empty();
    let visible: Vec<usize> = if filtering {
        log.commits
            .iter()
            .enumerate()
            .filter(|(_, c)| util::commit_matches(c, &tab.history_filter))
            .map(|(i, _)| i)
            .collect()
    } else {
        (0..log.commits.len()).collect()
    };
    let head = tab.snapshot.as_ref().and_then(|s| s.head.commit.clone());
    let graph_w = if filtering {
        LANE_W
    } else {
        let lanes = log.graph.iter().map(|r| r.width()).max().unwrap_or(1).min(MAX_LANES + 1);
        LANE_W * lanes as f32 + 4.0
    };
    let now = util::now_secs();

    // columns follow the window's width; below the narrowest usable table, scroll sideways
    let [graph_w, desc_w, author_w, date_w, sha_w] = column_widths(ui.available_width(), graph_w);
    let table_w = graph_w + desc_w + author_w + date_w + sha_w + 5.0 * 8.0;
    egui::ScrollArea::horizontal().id_salt("history_h").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_min_width(table_w);
        rows(ui, tab, &visible, filtering, head.as_deref(), now, [graph_w, desc_w, author_w, date_w, sha_w], actions);
    });
}

/// Shows only the history of HEAD, or of every branch (highlighted while only HEAD's is shown).
/// Shows one history (HEAD's, or the branch clicked in the sidebar) or every branch's. Returns whether it
/// was clicked.
fn head_toggle(ui: &mut Ui, head_only: &mut bool, following: Option<&str>) -> bool {
    let (label, hover) = head_toggle_text(*head_only, following);
    let r = ui
        .add(crate::theme::toggle_button(egui_phosphor::regular::GIT_BRANCH, &label, *head_only).small())
        .on_hover_text(hover);
    if r.clicked() {
        *head_only = !*head_only;
    }
    r.clicked()
}

/// The label and hover text of the one-history button; `following` is the branch followed instead of HEAD.
fn head_toggle_text(head_only: bool, following: Option<&str>) -> (String, String) {
    match (head_only, following) {
        (true, Some(b)) => (
            format!("{b} only"),
            format!(
                "Showing only the history of {b} (the branch clicked in the sidebar), and of its remote branch \
                 while remote branches are shown. Click the current branch to go back to HEAD's, or here to \
                 show every branch"
            ),
        ),
        (true, None) => (
            "HEAD only".into(),
            "Showing only the history of HEAD (the current branch), and of its remote branch (e.g. \
             origin/main, with commits to pull) while remote branches are shown; click a branch in the \
             sidebar to show its history instead, or here to show every branch"
                .into(),
        ),
        (false, _) => ("HEAD only".into(), "Showing every branch: click to show only the history of HEAD".into()),
    }
}

/// Shows or hides remote branches in history (a highlighted button while they are shown). With only
/// HEAD's history shown, it only shows or hides remote branch labels.
fn remote_toggle(ui: &mut Ui, remotes: &mut bool, head_only: bool) {
    let r = ui
        .add(crate::theme::toggle_button(egui_phosphor::regular::CLOUD, "Remote branches", *remotes).small())
        .on_hover_text(match (*remotes, head_only) {
            (true, false) => "Showing remote branches: click to hide them and the commits only they reach",
            (true, true) => {
                "Showing the current branch's remote branch (its upstream) and remote branch labels: click to \
                 hide them"
            }
            (false, _) => "Remote branches are hidden: click to show them",
        });
    if r.clicked() {
        *remotes = !*remotes;
    }
}

/// Widths of the graph, description, author, date and SHA columns for a table `width` wide.
/// The description takes what is left; the graph is capped so it cannot crowd it out. Below the
/// narrowest usable table the columns keep their minimum widths (and the table scrolls sideways).
fn column_widths(width: f32, graph: f32) -> [f32; 5] {
    const SPACING: f32 = 5.0 * 8.0;
    const MIN_DESC: f32 = 160.0;
    let sha = 64.0;
    let width = width - SPACING;
    let graph = graph.min((width * 0.3).max(LANE_W * 2.0));
    let author = (width * 0.15).clamp(70.0, 200.0);
    let date = (width * 0.11).clamp(70.0, 140.0);
    let desc = (width - graph - author - date - sha).max(MIN_DESC);
    [graph, desc, author, date, sha]
}

#[allow(clippy::too_many_arguments)]
fn rows(
    ui: &mut Ui,
    tab: &mut RepoTab,
    visible: &[usize],
    filtering: bool,
    head: Option<&str>,
    now: i64,
    [graph_w, desc_w, author_w, date_w, sha_w]: [f32; 5],
    actions: &mut Vec<Action>,
) {
    let Some(log) = &tab.log else { return };
    let mut builder = TableBuilder::new(ui)
        .id_salt("history")
        .striped(true)
        .sense(Sense::click())
        .cell_margin(egui::Margin::symmetric(4, 0))
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(graph_w))
        .column(Column::exact(desc_w).clip(true))
        .column(Column::exact(author_w).clip(true))
        .column(Column::exact(date_w).clip(true))
        .column(Column::exact(sha_w))
        .auto_shrink([false, false]);
    // stays pending while the commit is not loaded yet (e.g. history being reloaded with every branch)
    if tab.scroll_to_selected
        && let Some(sel) = &tab.selected_commit
        && let Some(pos) = visible.iter().position(|&i| &log.commits[i].id == sel)
    {
        tab.scroll_to_selected = false;
        builder = builder.scroll_to_row(pos, Some(egui::Align::Center));
    }
    let selected = tab.selected_commit.clone();
    let picked = tab.picked.clone();
    let squash_check = tab.squash_check.clone();
    let mut new_picked: Option<BTreeSet<String>> = None;
    let empty = Vec::new();
    builder
        .header(20.0, |mut h| {
            h.col(|ui| {
                // one or two lanes leave no room for the word: "Gr…" reads as a mistake
                if ui.available_width() >= 46.0 {
                    ui.strong("Graph");
                } else {
                    ui.strong(egui_phosphor::regular::GIT_COMMIT).on_hover_text("Graph");
                }
            });
            h.col(|ui| {
                ui.strong("Description");
            });
            h.col(|ui| {
                ui.strong("Author");
            });
            h.col(|ui| {
                ui.strong("Date");
            });
            h.col(|ui| {
                ui.strong("SHA");
            });
        })
        .body(|body| {
            body.rows(ROW_H, visible.len(), |mut row| {
                let idx = visible[row.index()];
                let c = &log.commits[idx];
                let labels = log.labels.get(&c.id).unwrap_or(&empty);
                row.set_selected(selected.as_deref() == Some(c.id.as_str()) || picked.contains(&c.id));
                row.col(|ui| {
                    let rect = ui.max_rect();
                    let rect =
                        Rect::from_min_max(pos2(rect.left(), rect.top()), pos2(rect.right(), rect.top() + ROW_H));
                    if filtering {
                        ui.painter().circle_filled(
                            pos2(rect.left() + LANE_W / 2.0, rect.center().y),
                            4.0,
                            theme::lane(0),
                        );
                    } else if let Some(g) = log.graph.get(idx) {
                        paint_graph_row(ui.painter(), rect, g, head == Some(c.id.as_str()));
                    }
                });
                row.col(|ui| {
                    for l in labels {
                        ref_badge(ui, l);
                    }
                    let mut t = RichText::new(&c.summary);
                    if c.parents.len() > 1 {
                        t = t.weak();
                    }
                    ui.add(egui::Label::new(t).truncate().selectable(false));
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(&c.author_name).truncate().selectable(false));
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(util::relative_time(now, c.author_time)).truncate().selectable(false))
                        .on_hover_text(util::absolute_time(c.author_time, c.author_offset));
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(RichText::new(&c.short_id).monospace()).selectable(false));
                });
                let resp = row.response();
                if resp.clicked() {
                    let mods = resp.ctx.input(|i| i.modifiers);
                    if mods.command {
                        // Toggle; the first Ctrl+click also keeps the current commit.
                        let mut p = picked.clone();
                        if p.is_empty()
                            && let Some(s) = &selected
                        {
                            p.insert(s.clone());
                        }
                        if !p.remove(&c.id) {
                            p.insert(c.id.clone());
                        }
                        new_picked = Some(p);
                    } else if mods.shift {
                        let ids: Vec<String> = visible.iter().map(|&i| log.commits[i].id.clone()).collect();
                        new_picked = Some(
                            util::range_between(&ids, selected.as_deref().unwrap_or(""), &c.id).into_iter().collect(),
                        );
                    } else {
                        actions.push(Action::SelectCommit(c.id.clone()));
                        new_picked = Some(BTreeSet::new());
                    }
                }
                if resp.double_clicked()
                    && let Some(b) = labels.iter().find(|l| l.kind == RefKind::LocalBranch && !l.is_head)
                {
                    actions.push(Action::Checkout(b.name.clone()));
                }
                resp.context_menu(|ui| {
                    if picked.len() > 1 && picked.contains(&c.id) {
                        let order = picked_order(log, &picked);
                        if squash_button(ui, squash_check.as_ref(), log, &order, actions) {
                            ui.close();
                        }
                        if ui.button(format!("Cherry-pick {} commits…", order.len())).clicked() {
                            actions.push(cherry_pick_many(log, order));
                            ui.close();
                        }
                        if ui.button("Copy SHAs").clicked() {
                            actions.push(Action::Copy(picked_order(log, &picked).join("\n")));
                            ui.close();
                        }
                        if ui.button("Clear selection").clicked() {
                            new_picked = Some(BTreeSet::new());
                            ui.close();
                        }
                    } else {
                        commit_menu(ui, c, labels, head == Some(c.id.as_str()), actions);
                    }
                });
            });
        });
    if let Some(p) = new_picked {
        let order = picked_order(log, &p);
        tab.picked = p;
        tab.squash_check = None;
        if order.len() > 1 {
            actions.push(Action::CheckSquash(order));
        }
    }
}

/// Picked commits that are in the loaded log, oldest first.
fn picked_order(log: &LogData, picked: &BTreeSet<String>) -> Vec<String> {
    let ids: Vec<String> = log.commits.iter().map(|c| c.id.clone()).collect();
    util::oldest_first(&ids, picked)
}

/// The squash dialog for `order` (oldest first), its message the commits' messages oldest first,
/// separated by a blank line.
fn squash_dialog(log: &LogData, order: Vec<String>, pushed_to: Vec<String>) -> Action {
    let commits: Vec<&gitout_core::model::CommitInfo> =
        order.iter().filter_map(|id| log.commits.iter().find(|c| &c.id == id)).collect();
    let message = commits.iter().map(|c| c.message.trim()).collect::<Vec<_>>().join("\n\n");
    let lines = commits.iter().map(|c| format!("{} {}", c.short_id, c.summary)).collect();
    Action::Dialog(Dialog::Squash { commits: order, lines, message, pushed_to })
}

/// The squash button or menu item for the picked commits (oldest first): enabled once the
/// repository says they can be squashed, otherwise with the reason.
fn squash_button(
    ui: &mut Ui,
    check: Option<&crate::tab::SquashCheck>,
    log: &LogData,
    order: &[String],
    actions: &mut Vec<Action>,
) -> bool {
    let state = check.filter(|(c, _)| c == order).map(|(_, r)| r.clone());
    let text = format!("Squash {} commits…", order.len());
    let r = ui.add_enabled(matches!(state, Some(Ok(_))), egui::Button::new(text));
    let r = match &state {
        Some(Ok(pushed)) if pushed.is_empty() => {
            r.on_hover_text("Combine them into one commit with a message you write")
        }
        Some(Ok(pushed)) => r.on_hover_text(format!(
            "Combine them into one commit with a message you write.\nAlready pushed to {}: the next push needs force.",
            pushed.join(", ")
        )),
        Some(Err(why)) => r.on_disabled_hover_text(why.as_str()),
        None => r.on_disabled_hover_text("Checking whether these commits can be squashed…"),
    };
    if r.clicked()
        && let Some(Ok(pushed)) = state
    {
        actions.push(squash_dialog(log, order.to_vec(), pushed));
        return true;
    }
    false
}

fn cherry_pick_many(log: &LogData, order: Vec<String>) -> Action {
    let lines: Vec<String> = order
        .iter()
        .filter_map(|id| log.commits.iter().find(|c| &c.id == id))
        .map(|c| format!("{} {}", c.short_id, c.summary))
        .collect();
    Action::Dialog(Dialog::Confirm {
        title: "Cherry-pick".into(),
        message: format!(
            "Apply these {} commits, oldest first, on top of the current branch?\n\n{}",
            order.len(),
            lines.join("\n")
        ),
        op: Op::CherryPick { commits: order },
        danger: false,
    })
}

fn detail(ui: &mut Ui, tab: &mut RepoTab, settings: &mut Settings, actions: &mut Vec<Action>) {
    let Some(sel) = &tab.selected_commit else {
        ui.centered_and_justified(|ui| ui.weak("Select a commit to see its details"));
        return;
    };
    let Some(CommitDetail { info, files, selected_file }) = &mut tab.commit_detail else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak(format!("Loading {}", &sel[..sel.len().min(7)]));
        });
        return;
    };
    egui::Panel::left("commit_files").resizable(true).default_size(300.0).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(&info.summary).strong().size(15.0)).wrap());
            ui.horizontal(|ui| {
                ui.monospace(&info.short_id);
                if ui
                    .add(crate::theme::tool_button(egui_phosphor::regular::COPY, "").small())
                    .on_hover_text("Copy SHA")
                    .clicked()
                {
                    actions.push(Action::Copy(info.id.clone()));
                }
            });
            ui.label(format!("{} <{}>", info.author_name, info.author_email));
            ui.weak(util::absolute_time(info.author_time, info.author_offset));
            if info.committer_name != info.author_name {
                ui.weak(format!("Committed by {}", info.committer_name));
            }
            if !info.parents.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Parents:");
                    for p in &info.parents {
                        if ui.link(RichText::new(&p[..7.min(p.len())]).monospace()).clicked() {
                            actions.push(Action::SelectCommit(p.clone()));
                            tab.scroll_to_selected = true;
                        }
                    }
                });
            }
            let body = info.message.trim_end().split_once('\n').map_or("", |(_, b)| b).trim();
            if !body.is_empty() {
                ui.separator();
                ui.add(egui::Label::new(body).wrap());
            }
            ui.separator();
            ui.strong(format!("{} file(s) changed", files.len()));
            for (i, f) in files.iter().enumerate() {
                let (a, r) = f.diff.added_removed();
                let r = ui.horizontal(|ui| {
                    theme::kind_badge(ui, f.diff.kind);
                    let resp = ui.add(egui::Button::selectable(*selected_file == i, f.diff.path.as_str()).truncate());
                    ui.weak(format!("+{a} -{r}"));
                    resp
                });
                if r.inner.clicked() {
                    *selected_file = i;
                }
                r.inner.context_menu(|ui| {
                    if ui.button("Checkout this version of the file").clicked() {
                        actions
                            .push(Action::Run(Op::CheckoutFileAt { rev: info.id.clone(), path: f.diff.path.clone() }));
                        ui.close();
                    }
                    let target = DiffTarget::Commit(info.id.clone());
                    if f.diff.kind != gitout_core::model::ChangeKind::Deleted {
                        crate::views::open_in_editor_item(ui, &f.diff.path, actions);
                    }
                    if ui.button("Open in diff tool").clicked() {
                        actions.push(Action::DiffTool { target: target.clone(), path: f.diff.path.clone() });
                        ui.close();
                    }
                    if ui.button("Open in external diff tool").clicked() {
                        actions.push(Action::ExternalDiffTool { target, path: f.diff.path.clone() });
                        ui.close();
                    }
                    if ui.button("Copy path").clicked() {
                        actions.push(Action::Copy(f.diff.path.clone()));
                        ui.close();
                    }
                });
            }
        });
    });
    egui::CentralPanel::default_margins().show(ui, |ui| match files.get(*selected_file) {
        Some(d) => {
            let mut none = Default::default();
            diff::show(ui, d, DiffMode::ReadOnly, &mut none, settings, actions);
        }
        None => {
            ui.weak("No file changes");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_history_button_names_the_branch_followed() {
        assert_eq!(head_toggle_text(true, None).0, "HEAD only");
        let (label, hover) = head_toggle_text(true, Some("origin/feature"));
        assert_eq!(label, "origin/feature only");
        assert!(hover.contains("history of origin/feature"), "{hover}");
        assert_eq!(head_toggle_text(false, Some("feature")).0, "HEAD only", "every branch: nothing followed");
        assert_eq!(crate::tab::branch_name("refs/remotes/origin/feature"), "origin/feature");
        assert_eq!(crate::tab::branch_name("refs/heads/a/b"), "a/b");
    }

    #[test]
    fn columns_fill_the_width_and_keep_minimums_when_narrow() {
        let sum = |w: [f32; 5]| w.iter().sum::<f32>() + 40.0;
        for width in [900.0, 1400.0, 2400.0] {
            let w = column_widths(width, 60.0);
            assert!((sum(w) - width).abs() < 0.5, "{width}: {w:?} fills the width");
            assert_eq!(w[0], 60.0, "a narrow graph keeps its width");
        }
        let wide = column_widths(2400.0, 60.0);
        let mid = column_widths(1200.0, 60.0);
        assert!(wide[1] > mid[1] && wide[2] >= mid[2], "columns grow with the window");
        // a very wide graph is capped, leaving room for the description
        let w = column_widths(1000.0, 900.0);
        assert!(w[0] <= 0.3 * 960.0 + 0.5 && w[1] >= 160.0, "{w:?}");
        // too narrow to fit: minimums, wider than the window (it scrolls)
        let w = column_widths(300.0, 60.0);
        assert_eq!(w[1], 160.0);
        assert!(sum(w) > 300.0);
    }

    fn log_of(ids: &[&str]) -> LogData {
        let commit = |id: &str| CommitInfo {
            id: id.into(),
            short_id: id.into(),
            summary: format!("msg {id}"),
            message: String::new(),
            author_name: String::new(),
            author_email: String::new(),
            author_time: 0,
            author_offset: 0,
            committer_name: String::new(),
            committer_email: String::new(),
            committer_time: 0,
            parents: vec![],
        };
        LogData {
            commits: ids.iter().map(|i| commit(i)).collect(),
            graph: vec![],
            labels: Default::default(),
            truncated: false,
        }
    }

    #[test]
    fn squash_dialog_starts_with_the_messages_oldest_first() {
        let mut log = log_of(&["c3", "c2", "c1"]);
        log.commits[0].message = "Third\n\nwith a body\n".into();
        log.commits[2].message = "First\n".into();
        let picked: BTreeSet<String> = ["c3".to_string(), "c1".to_string()].into();
        match squash_dialog(&log, picked_order(&log, &picked), vec!["origin/x".into()]) {
            Action::Dialog(Dialog::Squash { commits, lines, message, pushed_to }) => {
                assert_eq!(pushed_to, ["origin/x"]);
                assert_eq!(commits, ["c1", "c3"]);
                assert_eq!(message, "First\n\nThird\n\nwith a body");
                assert_eq!(lines.len(), 2);
                assert!(lines[0].contains("c1"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn cherry_pick_many_applies_oldest_first() {
        let log = log_of(&["c3", "c2", "c1"]);
        let picked: BTreeSet<String> = ["c3".to_string(), "c1".to_string()].into();
        let order = picked_order(&log, &picked);
        assert_eq!(order, ["c1", "c3"]);
        match cherry_pick_many(&log, order) {
            Action::Dialog(Dialog::Confirm { op: Op::CherryPick { commits }, message, .. }) => {
                assert_eq!(commits, ["c1", "c3"]);
                assert!(message.find("msg c1").unwrap() < message.find("msg c3").unwrap());
            }
            other => panic!("{other:?}"),
        }
    }
    use gitout_core::graph::GraphLine;

    #[test]
    fn graph_painting_does_not_panic_on_wide_rows() {
        let ctx = egui::Context::default();
        let row = GraphRow {
            node_col: 40,
            node_color: 3,
            lines: vec![GraphLine { segment: Segment::Lower, from: 40, to: 2, color: 1 }],
        };
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(100.0, ROW_H));
            paint_graph_row(ui.painter(), rect, &row, true);
        });
        // egui debug-asserts that texture deltas are consumed; we have no renderer here.
        out.textures_delta.clear();
    }
}
