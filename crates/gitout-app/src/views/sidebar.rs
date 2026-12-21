//! Left sidebar: views, branches, remotes, tags, stashes, worktrees, submodules.

use std::collections::BTreeSet;
use std::path::Path;

use egui::{RichText, Ui};
use egui_phosphor::regular as icon;
use gitout_core::Op;
use gitout_core::model::{BranchInfo, PushForce, RepoSnapshot, SubmoduleState};

use crate::dialogs::{Dialog, WorktreeMode};
use crate::settings::Settings;
use crate::tab::{Action, RepoTab, View};
use crate::theme;
use crate::util::{local_name_for_remote, name_matches};

/// Collapse all / expand all for the sidebar sections, for one frame.
#[derive(Debug, Default)]
pub struct Fold {
    /// Open (true) or close (false) every section this frame.
    pub set: Option<bool>,
    /// Some section is open (reported while drawing).
    pub any_open: bool,
    /// Close the remotes inside the Remotes section the next time it is drawn (it may be closed now).
    pub collapse_nested: bool,
}

fn section(
    ui: &mut Ui,
    fold: &mut Fold,
    id: &str,
    title: String,
    add: Option<(&str, Action)>,
    body: impl FnOnce(&mut Ui),
) -> Option<Action> {
    let mut clicked = None;
    let id = ui.make_persistent_id(id);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    if let Some(open) = fold.set {
        state.set_open(open);
    }
    fold.any_open |= state.is_open();
    state
        .show_header(ui, |ui| {
            ui.label(theme::section_title(title));
            if let Some((tip, action)) = add {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(theme::tool_button(icon::PLUS, "").small()).on_hover_text(tip).clicked() {
                        clicked = Some(action);
                    }
                });
            }
        })
        .body(body);
    clicked
}

fn confirm(title: &str, message: String, op: Op, danger: bool) -> Action {
    Action::Dialog(Dialog::Confirm { title: title.into(), message, op, danger })
}

fn new_branch_dialog(start: Option<String>, label: String) -> Action {
    Action::Dialog(Dialog::CreateBranch { start, start_label: label, name: String::new(), checkout: true })
}

pub fn show(ui: &mut Ui, tab: &mut RepoTab, settings: &mut Settings, actions: &mut Vec<Action>) {
    let changes = tab
        .snapshot
        .as_ref()
        .map(|s| s.status.staged.len() + s.status.unstaged.len() + s.status.conflicted.len())
        .unwrap_or(0);
    ui.add_space(4.0);
    let changes_label = if changes > 0 {
        format!("{}  Changes ({changes})", icon::NOTE_PENCIL)
    } else {
        format!("{}  Changes", icon::NOTE_PENCIL)
    };
    if ui
        .add(
            egui::Button::selectable(tab.view == View::Changes, changes_label)
                .min_size(egui::vec2(ui.available_width(), 0.0)),
        )
        .clicked()
    {
        actions.push(Action::ShowView(View::Changes));
    }
    if ui
        .add(
            egui::Button::selectable(tab.view == View::History, format!("{}  History", icon::CLOCK_COUNTER_CLOCKWISE))
                .min_size(egui::vec2(ui.available_width(), 0.0)),
        )
        .clicked()
    {
        actions.push(Action::ShowView(View::History));
    }
    let open = tab.terminals.tabs.len();
    let terminal_label = if open > 1 {
        format!("{}  Terminal ({open})", icon::TERMINAL_WINDOW)
    } else {
        format!("{}  Terminal", icon::TERMINAL_WINDOW)
    };
    if ui
        .add(
            egui::Button::selectable(tab.view == View::Terminal, terminal_label)
                .min_size(egui::vec2(ui.available_width(), 0.0)),
        )
        .on_hover_text("A shell in this repository's folder  (Ctrl+`)")
        .clicked()
    {
        actions.push(Action::ShowView(View::Terminal));
    }
    if let Some(c) = &tab.compare {
        let r = ui.horizontal(|ui| {
            let r = ui.add(
                egui::Button::selectable(
                    tab.view == View::Compare,
                    format!("{}  {}", icon::ARROWS_LEFT_RIGHT, c.other),
                )
                .truncate()
                .min_size(egui::vec2(ui.available_width() - 28.0, 0.0)),
            );
            let close = ui.add(theme::tool_button(icon::X, "").small()).on_hover_text("Close comparison").clicked();
            (r.clicked(), close)
        });
        let (open, close) = r.inner;
        if close {
            actions.push(Action::CloseCompare);
        } else if open {
            actions.push(Action::ShowView(View::Compare));
        }
    }
    ui.separator();
    let mut set = None;
    ui.horizontal(|ui| {
        let (glyph, tip) = if tab.sidebar_any_open {
            (icon::ARROWS_IN_LINE_VERTICAL, "Collapse all")
        } else {
            (icon::ARROWS_OUT_LINE_VERTICAL, "Expand all")
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(theme::tool_button(glyph, "").small()).on_hover_text(tip).clicked() {
                set = Some(!tab.sidebar_any_open);
            }
            ui.add(
                egui::TextEdit::singleline(&mut tab.sidebar_filter)
                    .hint_text(format!("{}  Filter…", icon::MAGNIFYING_GLASS))
                    .desired_width(f32::INFINITY),
            );
        });
    });
    if set == Some(false) {
        tab.sidebar_collapse_nested = true;
    }
    ui.add_space(4.0);
    let Some(snap) = &tab.snapshot else {
        ui.spinner();
        return;
    };
    let filter = tab.sidebar_filter.clone();
    // branches deleted or checked out since are no longer picked
    tab.branch_picks.picked.retain(|n| snap.branches.iter().any(|b| &b.name == n && !b.is_head));
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
        tab.branch_picks.picked.clear();
    }
    let picks = &mut tab.branch_picks;
    let mut fold = Fold { set, any_open: false, collapse_nested: tab.sidebar_collapse_nested };
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let repo = repo_key(snap);
        if let Some(b) = branches(ui, &mut fold, snap, settings.favorites(repo), &filter, picks, actions) {
            settings.toggle_favorite(repo, &b);
        }
        remotes(ui, &mut fold, snap, &filter, actions);
        tags(ui, &mut fold, snap, &filter, actions);
        stashes(ui, &mut fold, snap, &filter, actions);
        worktrees(ui, &mut fold, snap, &filter, actions);
        submodules(ui, &mut fold, snap, &filter, actions);
    });
    tab.sidebar_any_open = fold.any_open;
    tab.sidebar_collapse_nested = fold.collapse_nested;
}

/// History follows a branch clicked (while it shows one history), or HEAD again for the branch checked out.
fn follow(b: &gitout_core::model::BranchInfo) -> Action {
    Action::FollowBranch((!b.is_head).then(|| b.full_ref.clone()))
}

fn select_commit(id: &str, actions: &mut Vec<Action>) {
    actions.push(Action::SelectCommit(id.to_string()));
    actions.push(Action::ShowView(View::History));
    actions.push(Action::ScrollToSelected);
}

/// Path that identifies a repository across its worktrees: the main worktree.
fn repo_key(snap: &RepoSnapshot) -> &Path {
    snap.worktrees.iter().find(|w| w.is_main).map(|w| w.path.as_path()).unwrap_or(&snap.workdir)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BranchGroup {
    Current,
    Favorite,
    Other,
}

/// Branches in sidebar order: the current branch, then favorites in name order, then the rest,
/// most recently used first (`BranchInfo::last_used`; same time: by name).
pub fn branch_order<'a>(
    branches: &'a [BranchInfo],
    favorites: Option<&BTreeSet<String>>,
) -> Vec<(&'a BranchInfo, BranchGroup)> {
    let mut v: Vec<_> = branches
        .iter()
        .map(|b| {
            let g = if b.is_head {
                BranchGroup::Current
            } else if favorites.is_some_and(|f| f.contains(&b.name)) {
                BranchGroup::Favorite
            } else {
                BranchGroup::Other
            };
            (b, g)
        })
        .collect();
    // stable: the snapshot's name order breaks ties
    v.sort_by_key(|(b, g)| (*g, std::cmp::Reverse(if *g == BranchGroup::Other { b.last_used } else { 0 })));
    v
}

/// Branches picked with Ctrl/Shift+click, to delete together.
#[derive(Debug, Default)]
pub struct BranchPicks {
    pub picked: BTreeSet<String>,
    /// Where a Shift+click range starts: the last branch clicked.
    pub anchor: Option<String>,
}

/// Applies a click on branch `name` (`order`: the branches as shown). Ctrl toggles it, Shift picks
/// the range from the anchor; the current branch is never picked (git can't delete it). Returns
/// true for a plain click, which clears the picks and does what a click did before.
pub fn pick_click(
    picked: &mut BTreeSet<String>,
    anchor: &mut Option<String>,
    order: &[String],
    current: &str,
    name: &str,
    ctrl: bool,
    shift: bool,
) -> bool {
    if shift {
        let from = anchor.clone().unwrap_or_else(|| name.to_string());
        *picked = crate::util::range_between(order, &from, name).into_iter().filter(|n| n != current).collect();
        false
    } else if ctrl {
        if name != current {
            if !picked.remove(name) {
                picked.insert(name.to_string());
            }
            *anchor = Some(name.to_string());
        }
        false
    } else {
        picked.clear();
        *anchor = Some(name.to_string());
        true
    }
}

/// Draws the branches section; returns a branch whose favorite state should toggle.
fn branches(
    ui: &mut Ui,
    fold: &mut Fold,
    snap: &RepoSnapshot,
    favorites: Option<&BTreeSet<String>>,
    filter: &str,
    picks: &mut BranchPicks,
    actions: &mut Vec<Action>,
) -> Option<String> {
    let add = ("New branch from HEAD", new_branch_dialog(None, "HEAD".into()));
    let current = snap.head.branch.clone().unwrap_or_else(|| "HEAD".into());
    let mut toggle = None;
    if let Some(a) = section(ui, fold, "sb_branches", format!("Branches  {}", snap.branches.len()), Some(add), |ui| {
        if snap.head.detached {
            ui.label(RichText::new(format!("{}  HEAD (detached)", icon::WARNING)).color(theme::WARNING));
        }
        let mut prev = None;
        let shown: Vec<_> = branch_order(&snap.branches, favorites)
            .into_iter()
            .filter(|(b, _)| name_matches(&b.name, filter))
            .collect();
        let order: Vec<String> = shown.iter().map(|(b, _)| b.name.clone()).collect();
        for (b, group) in shown {
            if prev.is_some_and(|p| p != group) {
                ui.add_space(2.0);
                ui.separator();
            }
            prev = Some(group);
            let favorite = favorites.is_some_and(|f| f.contains(&b.name));
            let glyph = match group {
                BranchGroup::Current => icon::CHECK,
                BranchGroup::Favorite => icon::STAR,
                BranchGroup::Other => icon::GIT_BRANCH,
            };
            let mut text = RichText::new(format!("{glyph}  {}", b.name));
            if b.is_head {
                text = text.family(theme::semibold()).strong();
            }
            let r = ui.horizontal(|ui| {
                let r = ui.add(egui::Button::selectable(picks.picked.contains(&b.name), text).truncate());
                if b.ahead > 0 {
                    ui.label(RichText::new(format!("{}{}", icon::ARROW_UP, b.ahead)).small().color(theme::SUCCESS));
                }
                if b.behind > 0 {
                    ui.label(RichText::new(format!("{}{}", icon::ARROW_DOWN, b.behind)).small().color(theme::WARNING));
                }
                if b.is_head && favorite {
                    ui.label(RichText::new(icon::STAR).small()).on_hover_text("Favorite");
                }
                r
            });
            let r = r.inner.on_hover_text(branch_tooltip(b));
            if r.clicked() {
                let m = ui.input(|i| i.modifiers);
                let BranchPicks { picked, anchor } = picks;
                if pick_click(picked, anchor, &order, &current, &b.name, m.command, m.shift) {
                    actions.push(follow(b));
                    select_commit(&b.target, actions);
                }
            }
            if r.double_clicked() && !b.is_head {
                actions.push(Action::Checkout(b.name.clone()));
            }
            r.context_menu(|ui| {
                if picks.picked.len() > 1 && picks.picked.contains(&b.name) {
                    // in the order shown
                    let names: Vec<String> = order.iter().filter(|n| picks.picked.contains(*n)).cloned().collect();
                    let text = format!("{}  Delete {} branches…", icon::TRASH, names.len());
                    if ui.button(text).clicked() {
                        actions.push(Action::Dialog(Dialog::DeleteBranches { names, force: false }));
                        ui.close();
                    }
                    if ui.button("Clear selection").clicked() {
                        picks.picked.clear();
                        ui.close();
                    }
                    return;
                }
                let label = if favorite { "Remove from favorites" } else { "Add to favorites" };
                if ui.button(format!("{}  {label}", icon::STAR)).clicked() {
                    toggle = Some(b.name.clone());
                    ui.close();
                }
                ui.separator();
                branch_menu(ui, b, &current, snap, actions)
            });
        }
    }) {
        actions.push(a);
    }
    toggle
}

fn branch_tooltip(b: &BranchInfo) -> String {
    let mut s = format!("{}\n{}", b.name, b.summary);
    if let Some(u) = &b.upstream {
        s += &format!("\nTracking {u} (ahead {}, behind {})", b.ahead, b.behind);
    }
    s
}

fn branch_menu(ui: &mut Ui, b: &BranchInfo, current: &str, snap: &RepoSnapshot, actions: &mut Vec<Action>) {
    let mut push = |a: Action, ui: &mut Ui| {
        actions.push(a);
        ui.close();
    };
    if !b.is_head {
        if ui.button(format!("Checkout {}", b.name)).clicked() {
            push(Action::Checkout(b.name.clone()), ui);
        }
        if ui.button(format!("Merge {} into {current}…", b.name)).clicked() {
            push(Action::Dialog(Dialog::Merge { target: b.name.clone(), mode: Default::default() }), ui);
        }
        if ui.button(format!("Rebase {current} onto {}…", b.name)).clicked() {
            push(Action::Dialog(Dialog::Rebase { onto: b.name.clone(), autostash: true }), ui);
        }
        if ui.button(format!("Interactive rebase {current} onto {}…", b.name)).clicked() {
            push(Action::StartInteractiveRebase { base: Some(b.name.clone()) }, ui);
        }
        if ui.button("Compare with HEAD").clicked() {
            push(Action::Compare(b.name.clone()), ui);
        }
        ui.separator();
    }
    if ui.button("New branch from here…").clicked() {
        push(new_branch_dialog(Some(b.name.clone()), b.name.clone()), ui);
    }
    if ui.button("Rename…").clicked() {
        push(Action::Dialog(Dialog::RenameBranch { old: b.name.clone(), new: b.name.clone() }), ui);
    }
    if !b.is_head && ui.button("Delete…").clicked() {
        push(Action::Dialog(Dialog::DeleteBranch { name: b.name.clone(), force: false }), ui);
    }
    ui.separator();
    if !snap.remotes.is_empty() && ui.button("Push…").clicked() {
        let (remote, _) = upstream_parts(b, snap);
        push(
            Action::Dialog(Dialog::Push {
                remote,
                branch: b.name.clone(),
                set_upstream: b.upstream.is_none(),
                force: PushForce::No,
            }),
            ui,
        );
    }
    if !snap.remotes.is_empty() && ui.button("Set upstream…").clicked() {
        push(
            Action::Dialog(Dialog::SetUpstream {
                branch: b.name.clone(),
                upstream: b.upstream.clone().unwrap_or_default(),
            }),
            ui,
        );
    }
    if ui.button("Copy name").clicked() {
        push(Action::Copy(b.name.clone()), ui);
    }
}

/// Remote name for pushing a branch: its upstream's remote, or the first remote.
pub fn upstream_parts(b: &BranchInfo, snap: &RepoSnapshot) -> (String, String) {
    if let Some(u) = &b.upstream
        && let Some(r) =
            snap.remotes.iter().filter(|r| u.starts_with(&format!("{}/", r.name))).max_by_key(|r| r.name.len())
    {
        return (r.name.clone(), u[r.name.len() + 1..].to_string());
    }
    let remote = snap
        .remotes
        .iter()
        .find(|r| r.name == "origin")
        .or(snap.remotes.first())
        .map(|r| r.name.clone())
        .unwrap_or_default();
    (remote, b.name.clone())
}

fn remotes(ui: &mut Ui, fold: &mut Fold, snap: &RepoSnapshot, filter: &str, actions: &mut Vec<Action>) {
    let add = ("Add remote", Action::Dialog(Dialog::AddRemote { name: String::new(), url: String::new() }));
    let names: Vec<String> = snap.remotes.iter().map(|r| r.name.clone()).collect();
    let current = snap.head.branch.clone().unwrap_or_else(|| "HEAD".into());
    let collapse_nested = fold.collapse_nested;
    let mut nested_drawn = false;
    let added = section(ui, fold, "sb_remotes", format!("Remotes  {}", snap.remotes.len()), Some(add), |ui| {
        for remote in &snap.remotes {
            let id = ui.make_persistent_id(("remote", &remote.name));
            nested_drawn = true;
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            if collapse_nested {
                state.set_open(false);
            }
            state
                .show_header(ui, |ui| {
                    let r = ui.add(
                        egui::Label::new(RichText::new(format!("{}  {}", icon::CLOUD, remote.name)))
                            .sense(egui::Sense::click()),
                    );
                    let r = r.on_hover_text(&remote.url);
                    r.context_menu(|ui| {
                        if ui.button("Fetch").clicked() {
                            actions.push(Action::Run(Op::Fetch { remote: Some(remote.name.clone()), prune: true }));
                            ui.close();
                        }
                        if ui.button("Rename…").clicked() {
                            actions.push(Action::Dialog(Dialog::RenameRemote {
                                old: remote.name.clone(),
                                new: remote.name.clone(),
                            }));
                            ui.close();
                        }
                        if ui.button("Remove…").clicked() {
                            actions.push(confirm(
                                "Remove remote",
                                format!("Remove remote {} and its remote-tracking branches?", remote.name),
                                Op::RemoveRemote { name: remote.name.clone() },
                                true,
                            ));
                            ui.close();
                        }
                        if ui.button("Copy URL").clicked() {
                            actions.push(Action::Copy(remote.url.clone()));
                            ui.close();
                        }
                    });
                })
                .body(|ui| {
                    for b in remote.branches.iter().filter(|b| name_matches(&b.name, filter)) {
                        let short = b.name.strip_prefix(&format!("{}/", remote.name)).unwrap_or(&b.name).to_string();
                        let r = ui
                            .add(egui::Button::selectable(false, short.as_str()).truncate())
                            .on_hover_text(&b.summary);
                        let local = local_name_for_remote(&b.name, &names);
                        let checkout = Action::Dialog(Dialog::CheckoutRemote {
                            remote_branch: b.name.clone(),
                            local_name: local.clone(),
                        });
                        if r.clicked() {
                            actions.push(follow(b));
                            select_commit(&b.target, actions);
                        }
                        if r.double_clicked() {
                            actions.push(checkout.clone());
                        }
                        r.context_menu(|ui| {
                            if ui.button("Checkout as local branch…").clicked() {
                                actions.push(checkout.clone());
                                ui.close();
                            }
                            if ui.button(format!("Merge into {current}…")).clicked() {
                                actions.push(Action::Dialog(Dialog::Merge {
                                    target: b.name.clone(),
                                    mode: Default::default(),
                                }));
                                ui.close();
                            }
                            if ui.button(format!("Rebase {current} onto this…")).clicked() {
                                actions.push(Action::Dialog(Dialog::Rebase { onto: b.name.clone(), autostash: true }));
                                ui.close();
                            }
                            if ui.button("Compare with HEAD").clicked() {
                                actions.push(Action::Compare(b.name.clone()));
                                ui.close();
                            }
                            if ui.button("New branch from here…").clicked() {
                                actions.push(new_branch_dialog(Some(b.name.clone()), b.name.clone()));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Delete on remote…").clicked() {
                                actions.push(confirm(
                                    "Delete remote branch",
                                    format!("Delete branch {short} on remote {}?", remote.name),
                                    Op::DeleteRemoteBranch { remote: remote.name.clone(), branch: short.clone() },
                                    true,
                                ));
                                ui.close();
                            }
                            if ui.button("Copy name").clicked() {
                                actions.push(Action::Copy(b.name.clone()));
                                ui.close();
                            }
                        });
                    }
                });
        }
    });
    // the remotes inside were drawn (Remotes is open): Collapse all has reached them
    if nested_drawn || snap.remotes.is_empty() {
        fold.collapse_nested = false;
    }
    if let Some(a) = added {
        actions.push(a);
    }
}

fn tags(ui: &mut Ui, fold: &mut Fold, snap: &RepoSnapshot, filter: &str, actions: &mut Vec<Action>) {
    let add = (
        "Tag HEAD",
        Action::Dialog(Dialog::CreateTag {
            target: "HEAD".into(),
            label: "HEAD".into(),
            name: String::new(),
            message: String::new(),
        }),
    );
    if let Some(a) = section(ui, fold, "sb_tags", format!("Tags  {}", snap.tags.len()), Some(add), |ui| {
        for t in snap.tags.iter().rev().filter(|t| name_matches(&t.name, filter)) {
            let r = ui.add(egui::Button::selectable(false, format!("{}  {}", icon::TAG, t.name)).truncate());
            let r = match &t.message {
                Some(m) => r.on_hover_text(m),
                None => r,
            };
            if r.clicked() {
                select_commit(&t.target, actions);
            }
            r.context_menu(|ui| {
                if ui.button("Checkout (detached)").clicked() {
                    actions.push(Action::Checkout(t.name.clone()));
                    ui.close();
                }
                if ui.button("New branch from tag…").clicked() {
                    actions.push(new_branch_dialog(Some(t.name.clone()), t.name.clone()));
                    ui.close();
                }
                if ui.button("Compare with HEAD").clicked() {
                    actions.push(Action::Compare(t.name.clone()));
                    ui.close();
                }
                for r in &snap.remotes {
                    if ui.button(format!("Push to {}", r.name)).clicked() {
                        actions.push(Action::Run(Op::PushTag { remote: r.name.clone(), name: t.name.clone() }));
                        ui.close();
                    }
                }
                if ui.button("Delete…").clicked() {
                    actions.push(confirm(
                        "Delete tag",
                        format!("Delete local tag {}?", t.name),
                        Op::DeleteTag { name: t.name.clone() },
                        true,
                    ));
                    ui.close();
                }
                if ui.button("Copy name").clicked() {
                    actions.push(Action::Copy(t.name.clone()));
                    ui.close();
                }
            });
        }
    }) {
        actions.push(a);
    }
}

fn stashes(ui: &mut Ui, fold: &mut Fold, snap: &RepoSnapshot, filter: &str, actions: &mut Vec<Action>) {
    let add = (
        "Stash changes",
        Action::Dialog(Dialog::Stash { message: String::new(), include_untracked: true, keep_index: false }),
    );
    if let Some(a) = section(ui, fold, "sb_stashes", format!("Stashes  {}", snap.stashes.len()), Some(add), |ui| {
        for s in snap.stashes.iter().filter(|s| name_matches(&s.message, filter)) {
            let r = ui
                .add(egui::Button::selectable(false, format!("{}  {}", icon::ARCHIVE, s.message)).truncate())
                .on_hover_text(format!("stash@{{{}}}", s.index));
            if r.clicked() {
                actions.push(Action::SelectCommit(s.id.clone()));
                actions.push(Action::ShowView(View::History));
            }
            r.context_menu(|ui| {
                if ui.button("Apply").clicked() {
                    actions.push(Action::Run(Op::StashApply { index: s.index }));
                    ui.close();
                }
                if ui.button("Pop").clicked() {
                    actions.push(Action::Run(Op::StashPop { index: s.index }));
                    ui.close();
                }
                if ui.button("Drop…").clicked() {
                    actions.push(confirm(
                        "Drop stash",
                        format!("Drop \"{}\"? This cannot be undone.", s.message),
                        Op::StashDrop { index: s.index },
                        true,
                    ));
                    ui.close();
                }
            });
        }
    }) {
        actions.push(a);
    }
}

fn worktrees(ui: &mut Ui, fold: &mut Fold, snap: &RepoSnapshot, filter: &str, actions: &mut Vec<Action>) {
    let default_path = snap
        .workdir
        .parent()
        .map(|p| {
            p.join(format!(
                "{}-wt",
                snap.workdir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ))
        })
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let add = (
        "Add worktree",
        Action::Dialog(Dialog::AddWorktree {
            path: default_path,
            mode: WorktreeMode::NewBranch,
            branch: String::new(),
            start: String::new(),
        }),
    );
    if let Some(a) =
        section(ui, fold, "sb_worktrees", format!("Worktrees  {}", snap.worktrees.len()), Some(add), |ui| {
            for w in snap.worktrees.iter() {
                let path = w.path.display().to_string();
                let label = match (&w.branch, w.detached) {
                    (Some(b), _) => b.clone(),
                    (None, true) => {
                        format!("detached {}", w.head.as_deref().map(|h| &h[..7.min(h.len())]).unwrap_or(""))
                    }
                    _ => "(bare)".into(),
                };
                if !name_matches(&label, filter) && !name_matches(&path, filter) {
                    continue;
                }
                let mut text = RichText::new(format!(
                    "{}  {label}",
                    if w.is_current { icon::CHECK } else { icon::TREE_STRUCTURE }
                ));
                if w.is_current {
                    text = text.family(theme::semibold()).strong();
                }
                if w.prunable.is_some() {
                    text = text.color(theme::ERROR);
                }
                let r = ui.horizontal(|ui| {
                    let r = ui.add(egui::Button::selectable(false, text).truncate());
                    if w.locked.is_some() {
                        ui.label(icon::LOCK).on_hover_text("Locked");
                    }
                    if w.is_main {
                        ui.weak("main");
                    }
                    r
                });
                let mut tip = path.clone();
                if let Some(l) = &w.locked {
                    tip += &format!("\nLocked: {l}");
                }
                if let Some(p) = &w.prunable {
                    tip += &format!("\nPrunable: {p}");
                }
                let r = r.inner.on_hover_text(tip);
                if r.double_clicked() && !w.is_current && w.prunable.is_none() {
                    actions.push(Action::OpenRepo(w.path.clone()));
                }
                r.context_menu(|ui| {
                    if !w.is_current && w.prunable.is_none() && ui.button("Open in new tab").clicked() {
                        actions.push(Action::OpenRepo(w.path.clone()));
                        ui.close();
                    }
                    if !w.is_main {
                        if w.locked.is_some() {
                            if ui.button("Unlock").clicked() {
                                actions.push(Action::Run(Op::UnlockWorktree { path: w.path.clone() }));
                                ui.close();
                            }
                        } else if ui.button("Lock…").clicked() {
                            actions.push(Action::Dialog(Dialog::LockWorktree {
                                path: w.path.clone(),
                                reason: String::new(),
                            }));
                            ui.close();
                        }
                        if !w.is_current && ui.button("Remove…").clicked() {
                            actions.push(Action::Dialog(Dialog::RemoveWorktree { path: w.path.clone(), force: false }));
                            ui.close();
                        }
                    }
                    if ui.button("Prune stale worktrees").clicked() {
                        actions.push(Action::Run(Op::PruneWorktrees));
                        ui.close();
                    }
                    if ui.button("Copy path").clicked() {
                        actions.push(Action::Copy(path.clone()));
                        ui.close();
                    }
                });
            }
        })
    {
        actions.push(a);
    }
}

/// A short note on a submodule that needs attention, with its colour and an explanation.
pub fn submodule_note(state: SubmoduleState) -> Option<(&'static str, egui::Color32, &'static str)> {
    match state {
        SubmoduleState::UpToDate => None,
        SubmoduleState::Uninitialized => {
            Some(("not cloned", theme::WARNING, "Not cloned yet: Update fetches and checks it out"))
        }
        SubmoduleState::OutOfDate => Some((
            "other commit",
            theme::WARNING,
            "Checked out at a different commit than this repository records: Update checks out the recorded one, \
             or commit the submodule to record the new one",
        )),
        SubmoduleState::Modified => Some(("modified", theme::WARNING, "Has uncommitted changes inside it")),
    }
}

fn submodules(ui: &mut Ui, fold: &mut Fold, snap: &RepoSnapshot, filter: &str, actions: &mut Vec<Action>) {
    let add = ("Add submodule", Action::Dialog(Dialog::AddSubmodule { url: String::new(), path: String::new() }));
    let title = format!("Submodules  {}", snap.submodules.len());
    if let Some(a) = section(ui, fold, "sb_submodules", title, Some(add), |ui| {
        for s in &snap.submodules {
            if !name_matches(&s.path, filter) {
                continue;
            }
            let full = snap.workdir.join(&s.path);
            let cloned = s.state != SubmoduleState::Uninitialized;
            let r = ui.horizontal(|ui| {
                let r = ui.add(egui::Button::selectable(false, format!("{}  {}", icon::PACKAGE, s.path)).truncate());
                if let Some((note, color, _)) = submodule_note(s.state) {
                    ui.label(RichText::new(note).small().color(color));
                }
                r
            });
            let mut tip = s.url.clone().unwrap_or_default();
            if let Some(h) = &s.head {
                tip += &format!("\nChecked out: {}", &h[..h.len().min(10)]);
            }
            if let Some((_, _, why)) = submodule_note(s.state) {
                tip += &format!("\n{why}");
            }
            let r = r.inner.on_hover_text(tip.trim());
            if r.double_clicked() && cloned {
                actions.push(Action::OpenRepo(full.clone()));
            }
            r.context_menu(|ui| {
                if ui
                    .button("Update to recorded commit")
                    .on_hover_text("git submodule update --init --recursive")
                    .clicked()
                {
                    actions.push(Action::Run(Op::UpdateSubmodules { paths: vec![s.path.clone()], latest: false }));
                    ui.close();
                }
                if ui.button("Update to latest remote commit").on_hover_text(crate::views::repo::LATEST_TIP).clicked() {
                    actions.push(Action::Run(Op::UpdateSubmodules { paths: vec![s.path.clone()], latest: true }));
                    ui.close();
                }
                if cloned && ui.button("Open in new tab").clicked() {
                    actions.push(Action::OpenRepo(full.clone()));
                    ui.close();
                }
                ui.separator();
                if ui.button("Update all to recorded commits").clicked() {
                    actions.push(Action::Run(Op::UpdateSubmodules { paths: vec![], latest: false }));
                    ui.close();
                }
                if ui
                    .button("Update all to latest remote commits")
                    .on_hover_text(crate::views::repo::LATEST_TIP)
                    .clicked()
                {
                    actions.push(Action::Run(Op::UpdateSubmodules { paths: vec![], latest: true }));
                    ui.close();
                }
                if let Some(url) = &s.url
                    && ui.button("Copy URL").clicked()
                {
                    actions.push(Action::Copy(url.clone()));
                    ui.close();
                }
                if ui.button("Copy path").clicked() {
                    actions.push(Action::Copy(s.path.clone()));
                    ui.close();
                }
                ui.separator();
                if ui.button("Remove…").clicked() {
                    actions.push(confirm(
                        "Remove submodule",
                        format!(
                            "Remove the submodule {}? Its folder is deleted and the removal is staged; commit to \
                             record it. Uncommitted work inside it is lost.",
                            s.path
                        ),
                        Op::RemoveSubmodule { path: s.path.clone() },
                        true,
                    ));
                    ui.close();
                }
            });
        }
    }) {
        actions.push(a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitout_core::model::{HeadInfo, RemoteInfo, RepoState, WorkingStatus};

    fn snap(remotes: &[&str]) -> RepoSnapshot {
        RepoSnapshot {
            workdir: "/r".into(),
            head: HeadInfo::default(),
            state: RepoState::Clean,
            status: WorkingStatus::default(),
            branches: vec![],
            remotes: remotes
                .iter()
                .map(|r| RemoteInfo { name: r.to_string(), url: String::new(), branches: vec![] })
                .collect(),
            tags: vec![],
            stashes: vec![],
            worktrees: vec![],
            submodules: vec![],
            group_rules: None,
        }
    }

    fn branch(upstream: Option<&str>) -> BranchInfo {
        BranchInfo {
            name: "feat".into(),
            full_ref: String::new(),
            is_head: true,
            upstream: upstream.map(str::to_string),
            ahead: 0,
            behind: 0,
            target: String::new(),
            summary: String::new(),
            last_used: 0,
        }
    }

    #[test]
    fn clicking_a_branch_follows_it_and_the_current_one_goes_back_to_head() {
        let other = BranchInfo { full_ref: "refs/heads/feat".into(), is_head: false, ..branch(None) };
        let current = BranchInfo { full_ref: "refs/heads/main".into(), ..branch(None) };
        let remote = BranchInfo { full_ref: "refs/remotes/origin/feat".into(), is_head: false, ..branch(None) };
        let followed = |b| match follow(b) {
            Action::FollowBranch(f) => f,
            a => panic!("{a:?}"),
        };
        assert_eq!(followed(&other).as_deref(), Some("refs/heads/feat"));
        assert_eq!(followed(&remote).as_deref(), Some("refs/remotes/origin/feat"));
        assert_eq!(followed(&current), None, "HEAD");
    }

    #[test]
    fn current_branch_first_then_favorites_then_the_rest_most_recently_used_first() {
        let mk = |name: &str, head: bool, last_used: i64| BranchInfo {
            name: name.into(),
            is_head: head,
            last_used,
            ..branch(None)
        };
        // a and d used at the same time: by name
        let branches =
            [mk("a", false, 10), mk("b", false, 30), mk("c", true, 0), mk("d", false, 10), mk("e", false, 5)];
        let names = |favs: Option<&BTreeSet<String>>| {
            branch_order(&branches, favs).iter().map(|(b, g)| (b.name.clone(), *g)).collect::<Vec<_>>()
        };
        use BranchGroup::*;
        let s = |v: &str| v.to_string();
        assert_eq!(
            names(None),
            [(s("c"), Current), (s("b"), Other), (s("a"), Other), (s("d"), Other), (s("e"), Other)]
        );
        // favorites stay in name order
        let favs: BTreeSet<String> = ["e", "b", "c", "gone"].map(String::from).into();
        assert_eq!(
            names(Some(&favs)),
            [(s("c"), Current), (s("b"), Favorite), (s("e"), Favorite), (s("a"), Other), (s("d"), Other)]
        );
    }

    #[test]
    fn ctrl_and_shift_click_pick_branches() {
        let order: Vec<String> = ["main", "a", "b", "c", "d"].map(String::from).to_vec();
        let current = "main";
        let mut picked = BTreeSet::new();
        let mut anchor = None;
        let names = |p: &BTreeSet<String>| p.iter().cloned().collect::<Vec<_>>();
        let mut click = |name: &str, ctrl: bool, shift: bool, picked: &mut BTreeSet<String>| {
            pick_click(picked, &mut anchor, &order, current, name, ctrl, shift)
        };

        assert!(click("a", false, false, &mut picked), "a plain click acts as before");
        assert!(picked.is_empty());
        assert!(!click("b", true, false, &mut picked));
        assert!(!click("d", true, false, &mut picked));
        assert_eq!(names(&picked), ["b", "d"]);
        click("d", true, false, &mut picked);
        assert_eq!(names(&picked), ["b"], "Ctrl+click again unpicks");
        click("main", true, false, &mut picked);
        assert_eq!(names(&picked), ["b"], "the current branch can't be deleted, so it can't be picked");
        click("b", true, false, &mut picked);
        click("a", true, false, &mut picked);
        click("c", false, true, &mut picked);
        assert_eq!(names(&picked), ["a", "b", "c"], "Shift+click: the range from the last Ctrl+click");
        click("main", false, true, &mut picked);
        assert_eq!(names(&picked), ["a"], "a range over the current branch leaves it out");
        assert!(click("c", false, false, &mut picked));
        assert!(picked.is_empty(), "a plain click clears the picks");
    }

    #[test]
    fn collapse_all_closes_sections_and_says_when_all_are_closed() {
        let ctx = egui::Context::default();
        let frame = |set: Option<bool>| {
            let mut fold = Fold { set, ..Default::default() };
            let mut body_drawn = false;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                section(ui, &mut fold, "sb_test", "Test".into(), None, |_| body_drawn = true);
            });
            out.textures_delta.clear();
            (fold.any_open, body_drawn)
        };
        assert_eq!(frame(None), (true, true), "open by default");
        assert!(!frame(Some(false)).0, "collapse all: none open");
        // the body is drawn while it animates closed, then no more
        assert!((0..60).any(|_| frame(None) == (false, false)), "closes");
        assert_eq!(frame(None), (false, false), "stays collapsed");
        assert_eq!(frame(Some(true)), (true, true), "expand all");
    }

    #[test]
    fn push_target_uses_upstream_or_origin() {
        assert_eq!(
            upstream_parts(&branch(Some("up/stream/x")), &snap(&["origin", "up/stream"])),
            ("up/stream".into(), "x".into())
        );
        assert_eq!(upstream_parts(&branch(None), &snap(&["fork", "origin"])), ("origin".into(), "feat".into()));
        assert_eq!(upstream_parts(&branch(None), &snap(&["fork"])), ("fork".into(), "feat".into()));
        assert_eq!(upstream_parts(&branch(None), &snap(&[])), (String::new(), "feat".into()));
    }
}
