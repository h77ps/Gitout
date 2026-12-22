//! Modal dialogs for operations that need parameters or confirmation.

use std::path::PathBuf;

use egui::{RichText, Ui};
use gitout_core::Op;
use gitout_core::model::{MergeMode, PushForce, RepoSnapshot, ResetMode, WorktreeKind};

use crate::change_groups::GroupEdit;
use crate::tab::Action;
use crate::theme;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WorktreeMode {
    #[default]
    NewBranch,
    Existing,
    Detached,
}

impl WorktreeMode {
    pub const ALL: [WorktreeMode; 3] = [WorktreeMode::NewBranch, WorktreeMode::Existing, WorktreeMode::Detached];

    pub fn label(self) -> &'static str {
        match self {
            WorktreeMode::NewBranch => "New branch",
            WorktreeMode::Existing => "Existing branch",
            WorktreeMode::Detached => "Detached",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Dialog {
    Confirm {
        title: String,
        message: String,
        op: Op,
        danger: bool,
    },
    CreateBranch {
        start: Option<String>,
        start_label: String,
        name: String,
        checkout: bool,
    },
    RenameBranch {
        old: String,
        new: String,
    },
    Merge {
        target: String,
        mode: MergeMode,
    },
    Rebase {
        onto: String,
        autostash: bool,
    },
    Reset {
        target: String,
        label: String,
        mode: ResetMode,
    },
    CreateTag {
        target: String,
        label: String,
        name: String,
        message: String,
    },
    Stash {
        message: String,
        include_untracked: bool,
        keep_index: bool,
    },
    AddWorktree {
        path: String,
        mode: WorktreeMode,
        branch: String,
        start: String,
    },
    RemoveWorktree {
        path: PathBuf,
        force: bool,
    },
    LockWorktree {
        path: PathBuf,
        reason: String,
    },
    AddRemote {
        name: String,
        url: String,
    },
    RenameRemote {
        old: String,
        new: String,
    },
    Push {
        remote: String,
        branch: String,
        set_upstream: bool,
        force: PushForce,
    },
    CheckoutDirty {
        target: String,
    },
    CheckoutRemote {
        remote_branch: String,
        local_name: String,
    },
    SetUpstream {
        branch: String,
        upstream: String,
    },
    DeleteBranch {
        name: String,
        force: bool,
    },
    DeleteBranches {
        names: Vec<String>,
        force: bool,
    },
    AddSubmodule {
        url: String,
        path: String,
    },
    /// `commits` oldest first; `lines` describe them ("abc1234 Summary"); `pushed_to` lists remote
    /// branches that already have some of them.
    Squash {
        commits: Vec<String>,
        lines: Vec<String>,
        message: String,
        pushed_to: Vec<String>,
    },
    /// Confirm an undo (or redo) that changes files or takes pushed commits off a branch.
    Undo {
        entry: Box<gitout_core::undo::UndoEntry>,
        plan: gitout_core::undo::UndoPlan,
    },
    /// Undo the newest commit, keeping its changes staged; `pushed_to` lists remote branches that
    /// already have it.
    Uncommit {
        commit: String,
        summary: String,
        pushed_to: Vec<String>,
    },
    /// Name a new change group and put `paths` (maybe none) in it; `suggestions` are names used before.
    NewGroup {
        paths: Vec<String>,
        name: String,
        suggestions: Vec<String>,
    },
    RenameGroup {
        old: String,
        new: String,
    },
    /// Edit the change-group rules file.
    GroupRules {
        text: String,
    },
}

/// Where a submodule goes by default: the repository's name from its URL.
pub fn submodule_path_from_url(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches(['/', '\\']);
    let last = trimmed.rsplit(['/', ':', '\\']).next().unwrap_or_default();
    last.strip_suffix(".git").unwrap_or(last).to_string()
}

pub fn validate_ref_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Name is required".into());
    }
    match gitout_core::git2::Branch::name_is_valid(name) {
        Ok(true) => Ok(()),
        _ => Err(format!("'{name}' is not a valid name")),
    }
}

fn required(v: &str, what: &str) -> Result<String, String> {
    let v = v.trim();
    if v.is_empty() { Err(format!("{what} is required")) } else { Ok(v.to_string()) }
}

fn opt(v: &str) -> Option<String> {
    let v = v.trim();
    (!v.is_empty()).then(|| v.to_string())
}

impl Dialog {
    pub fn title(&self) -> String {
        match self {
            Dialog::Confirm { title, .. } => title.clone(),
            Dialog::CreateBranch { .. } => "Create branch".into(),
            Dialog::RenameBranch { old, .. } => format!("Rename branch {old}"),
            Dialog::Merge { target, .. } => format!("Merge {target}"),
            Dialog::Rebase { onto, .. } => format!("Rebase onto {onto}"),
            Dialog::Reset { label, .. } => format!("Reset to {label}"),
            Dialog::CreateTag { .. } => "Create tag".into(),
            Dialog::Stash { .. } => "Stash changes".into(),
            Dialog::AddWorktree { .. } => "Add worktree".into(),
            Dialog::RemoveWorktree { .. } => "Remove worktree".into(),
            Dialog::LockWorktree { .. } => "Lock worktree".into(),
            Dialog::AddRemote { .. } => "Add remote".into(),
            Dialog::RenameRemote { old, .. } => format!("Rename remote {old}"),
            Dialog::Push { .. } => "Push".into(),
            Dialog::CheckoutDirty { .. } => "Local changes".into(),
            Dialog::CheckoutRemote { remote_branch, .. } => format!("Checkout {remote_branch}"),
            Dialog::SetUpstream { branch, .. } => format!("Set upstream of {branch}"),
            Dialog::DeleteBranch { name, .. } => format!("Delete branch {name}"),
            Dialog::DeleteBranches { names, .. } => format!("Delete {} branches", names.len()),
            Dialog::AddSubmodule { .. } => "Add submodule".into(),
            Dialog::Squash { commits, .. } => format!("Squash {} commits", commits.len()),
            Dialog::Uncommit { .. } => "Uncommit last commit".into(),
            Dialog::Undo { entry, .. } => format!("{} {}", if entry.redo { "Redo" } else { "Undo" }, entry.label),
            Dialog::NewGroup { paths, .. } if paths.is_empty() => "New change group".into(),
            Dialog::NewGroup { paths, .. } => format!("New change group from {} file(s)", paths.len()),
            Dialog::RenameGroup { old, .. } => format!("Rename group {old}"),
            Dialog::GroupRules { .. } => "Change group rules".into(),
        }
    }

    /// Converts the dialog's current values into actions (primary button).
    pub fn submit(&self) -> Result<Vec<Action>, String> {
        let run = |op| Ok(vec![Action::Run(op)]);
        match self {
            Dialog::Confirm { op, .. } => run(op.clone()),
            Dialog::CreateBranch { start, name, checkout, .. } => {
                validate_ref_name(name)?;
                run(Op::CreateBranch { name: name.trim().into(), start: start.clone(), checkout: *checkout })
            }
            Dialog::RenameBranch { old, new } => {
                validate_ref_name(new)?;
                run(Op::RenameBranch { old: old.clone(), new: new.trim().into() })
            }
            Dialog::Merge { target, mode } => run(Op::Merge { target: target.clone(), mode: *mode }),
            Dialog::Rebase { onto, autostash } => run(Op::Rebase { onto: onto.clone(), autostash: *autostash }),
            Dialog::Reset { target, mode, .. } => run(Op::Reset { target: target.clone(), mode: *mode }),
            Dialog::CreateTag { target, name, message, .. } => {
                validate_ref_name(name)?;
                run(Op::CreateTag { name: name.trim().into(), target: target.clone(), message: opt(message) })
            }
            Dialog::Stash { message, include_untracked, keep_index } => run(Op::StashPush {
                message: opt(message),
                include_untracked: *include_untracked,
                keep_index: *keep_index,
            }),
            Dialog::AddWorktree { path, mode, branch, start } => {
                let path = PathBuf::from(required(path, "Path")?);
                let kind = match mode {
                    WorktreeMode::NewBranch => {
                        validate_ref_name(branch)?;
                        WorktreeKind::NewBranch { name: branch.trim().into(), start: opt(start) }
                    }
                    WorktreeMode::Existing => WorktreeKind::Existing { branch: required(branch, "Branch")? },
                    WorktreeMode::Detached => {
                        WorktreeKind::Detached { commit: opt(start).unwrap_or_else(|| "HEAD".into()) }
                    }
                };
                run(Op::AddWorktree { path, kind })
            }
            Dialog::RemoveWorktree { path, force } => run(Op::RemoveWorktree { path: path.clone(), force: *force }),
            Dialog::LockWorktree { path, reason } => run(Op::LockWorktree { path: path.clone(), reason: opt(reason) }),
            Dialog::AddRemote { name, url } => {
                validate_ref_name(name)?;
                run(Op::AddRemote { name: name.trim().into(), url: required(url, "URL")? })
            }
            Dialog::RenameRemote { old, new } => {
                validate_ref_name(new)?;
                run(Op::RenameRemote { old: old.clone(), new: new.trim().into() })
            }
            Dialog::Push { remote, branch, set_upstream, force } => run(Op::Push {
                remote: required(remote, "Remote")?,
                branch: required(branch, "Branch")?,
                set_upstream: *set_upstream,
                force: *force,
            }),
            // primary = carry changes over
            Dialog::CheckoutDirty { target } => run(Op::Checkout { target: target.clone() }),
            Dialog::CheckoutRemote { remote_branch, local_name } => {
                validate_ref_name(local_name)?;
                run(Op::CheckoutRemote { remote_branch: remote_branch.clone(), local_name: local_name.trim().into() })
            }
            Dialog::SetUpstream { branch, upstream } => {
                run(Op::SetUpstream { branch: branch.clone(), upstream: opt(upstream) })
            }
            Dialog::DeleteBranch { name, force } => run(Op::DeleteBranch { name: name.clone(), force: *force }),
            Dialog::DeleteBranches { names, force } => run(Op::DeleteBranches { names: names.clone(), force: *force }),
            Dialog::AddSubmodule { url, path } => {
                let url = required(url, "URL")?;
                let path = opt(path).unwrap_or_else(|| submodule_path_from_url(&url));
                run(Op::AddSubmodule { path: required(&path, "Path")?, url })
            }
            Dialog::Squash { commits, message, .. } => {
                if message.trim().is_empty() {
                    return Err("The squashed commit needs a message".into());
                }
                run(Op::Squash { commits: commits.clone(), message: message.clone() })
            }
            Dialog::Uncommit { commit, .. } => run(Op::Uncommit { commit: commit.clone() }),
            Dialog::Undo { entry, .. } => run(Op::Undo { entry: entry.clone() }),
            Dialog::NewGroup { paths, name, .. } => {
                let name = crate::change_groups::valid_name(name)?;
                let edit = if paths.is_empty() {
                    GroupEdit::Add(name.clone())
                } else {
                    GroupEdit::Assign { paths: paths.clone(), group: Some(name.clone()) }
                };
                // like a new repository tab, the new group's tab is shown
                Ok(vec![Action::EditGroups(edit), Action::SetFilePicks(Vec::new()), Action::ShowGroup(Some(name))])
            }
            Dialog::RenameGroup { old, new } => {
                let new = crate::change_groups::valid_name(new)?;
                Ok(vec![
                    Action::EditGroups(GroupEdit::Rename { old: old.clone(), new: new.clone() }),
                    Action::ShowGroup(Some(new)),
                ])
            }
            Dialog::GroupRules { text } => Ok(vec![Action::SaveGroupRules(text.clone())]),
        }
    }

    fn primary_label(&self) -> &'static str {
        match self {
            Dialog::Confirm { op: Op::Push { force: PushForce::WithLease, .. }, .. } => "Force push",
            Dialog::Confirm { op: Op::Push { force: PushForce::Force, .. }, .. } => "Force push (overwrite)",
            Dialog::Confirm { .. } => "Confirm",
            Dialog::CreateBranch { .. } => "Create",
            Dialog::RenameBranch { .. } | Dialog::RenameRemote { .. } => "Rename",
            Dialog::Merge { .. } => "Merge",
            Dialog::Rebase { .. } => "Rebase",
            Dialog::Reset { .. } => "Reset",
            Dialog::CreateTag { .. } => "Create tag",
            Dialog::Stash { .. } => "Stash",
            Dialog::AddWorktree { .. } => "Add worktree",
            Dialog::RemoveWorktree { .. } => "Remove",
            Dialog::LockWorktree { .. } => "Lock",
            Dialog::AddRemote { .. } => "Add",
            Dialog::Push { .. } => "Push",
            Dialog::CheckoutDirty { .. } => "Checkout (keep changes)",
            Dialog::CheckoutRemote { .. } => "Checkout",
            Dialog::SetUpstream { .. } => "Save",
            Dialog::DeleteBranch { .. } | Dialog::DeleteBranches { .. } => "Delete",
            Dialog::AddSubmodule { .. } => "Add submodule",
            Dialog::Squash { .. } => "Squash",
            Dialog::Uncommit { .. } => "Uncommit",
            Dialog::NewGroup { .. } => "Create group",
            Dialog::RenameGroup { .. } => "Rename",
            Dialog::GroupRules { .. } => "Save",
            Dialog::Undo { entry, .. } => {
                if entry.redo {
                    "Redo"
                } else {
                    "Undo"
                }
            }
        }
    }

    /// How wide the dialog is (less in a narrow window).
    fn width(&self) -> f32 {
        match self {
            Dialog::Squash { .. } => 560.0,
            _ => 440.0,
        }
    }

    fn is_dangerous(&self) -> bool {
        match self {
            Dialog::Confirm { danger, .. } => *danger,
            Dialog::Reset { mode, .. } => *mode == ResetMode::Hard,
            Dialog::RemoveWorktree { force, .. } => *force,
            Dialog::DeleteBranch { .. } | Dialog::DeleteBranches { .. } => true,
            Dialog::Push { force, .. } => *force != PushForce::No,
            _ => false,
        }
    }
}

pub enum DialogOutcome {
    Open,
    Cancel,
    Submit(Vec<Action>),
}

/// Draws the dialog as a modal. Returns what happened this frame.
pub fn show(dialog: &mut Dialog, ctx: &egui::Context, snapshot: Option<&RepoSnapshot>) -> DialogOutcome {
    let mut outcome = DialogOutcome::Open;
    let error_id = egui::Id::unique("dialog_error");
    let width = dialog.width();
    let modal = theme::modal(ctx, egui::Id::unique("gitout_dialog"), width, |ui| {
        ui.heading(dialog.title());
        ui.add_space(6.0);
        // the body scrolls when the dialog would not fit the window; the buttons stay in view
        let extra = theme::dialog_body(ui, |ui| body(dialog, ui, snapshot));
        if let Some(a) = extra {
            outcome = DialogOutcome::Submit(a);
        }
        if let Some(err) = ui.data(|d| d.get_temp::<String>(error_id)) {
            ui.colored_label(theme::ERROR, err);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            let label = dialog.primary_label();
            let btn = if dialog.is_dangerous() {
                egui::Button::new(RichText::new(label).color(egui::Color32::WHITE)).fill(theme::DANGER)
            } else {
                egui::Button::new(label)
            };
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
            if ui.add(btn).clicked()
                || (enter
                    && !matches!(dialog, Dialog::CreateTag { .. } | Dialog::Squash { .. } | Dialog::GroupRules { .. }))
            {
                match dialog.submit() {
                    Ok(a) => outcome = DialogOutcome::Submit(a),
                    Err(e) => {
                        ui.data_mut(|d| d.insert_temp(error_id, e));
                    }
                }
            }
            if ui.button("Cancel").clicked() {
                outcome = DialogOutcome::Cancel;
            }
        });
    });
    if modal.should_close() && matches!(outcome, DialogOutcome::Open) {
        outcome = DialogOutcome::Cancel;
    }
    if !matches!(outcome, DialogOutcome::Open) {
        ctx.data_mut(|d| d.remove::<String>(error_id));
    }
    outcome
}

fn text_row(ui: &mut Ui, label: &str, value: &mut String, hint: &str) -> egui::Response {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(f32::INFINITY))
}

/// Dialog-specific widgets. May return actions for secondary buttons.
fn body(dialog: &mut Dialog, ui: &mut Ui, snapshot: Option<&RepoSnapshot>) -> Option<Vec<Action>> {
    let first_focus = ui.memory(|m| m.focused().is_none());
    let focus = |r: egui::Response| {
        if first_focus {
            r.request_focus();
        }
    };
    match dialog {
        Dialog::Confirm { message, .. } => {
            ui.label(message.as_str());
        }
        Dialog::CreateBranch { start_label, name, checkout, .. } => {
            ui.label(format!("Starting at: {start_label}"));
            focus(text_row(ui, "Branch name", name, "feature/my-change"));
            ui.checkbox(checkout, "Check out after creating");
        }
        Dialog::RenameBranch { new, .. } | Dialog::RenameGroup { new, .. } => focus(text_row(ui, "New name", new, "")),
        Dialog::NewGroup { name, suggestions, .. } => {
            ui.label("Group name");
            ui.horizontal(|ui| {
                focus(ui.add(egui::TextEdit::singleline(name).desired_width(360.0).hint_text("Front end")));
                ui.add_enabled_ui(!suggestions.is_empty(), |ui| {
                    ui.menu_button(egui_phosphor::regular::CARET_DOWN, |ui| {
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for n in suggestions.iter() {
                                if ui.selectable_label(name == n, n).clicked() {
                                    *name = n.clone();
                                    ui.close();
                                }
                            }
                        });
                    })
                    .response
                    .on_hover_text("Names used before");
                });
            });
        }
        Dialog::GroupRules { text } => {
            ui.label(format!(
                "Saved as {} at the top of the worktree, so you can commit it and share it.",
                gitout_core::model::GROUP_RULES_FILE
            ));
            ui.weak(
                "[Name] starts a group; each line under it is a path pattern. Without * or ? a pattern matches \
                 part of the path (web/ matches a folder). * and ? stay in one folder, ** spans folders, and a \
                 pattern with no / matches the file name (*.css). The first group that matches wins.",
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                focus(
                    ui.add(
                        egui::TextEdit::multiline(text)
                            .code_editor()
                            .desired_rows(12)
                            .desired_width(f32::INFINITY)
                            .hint_text("[Front end]\nweb/\n*.css\n\n[Back end]\nserver/**/*.rs"),
                    ),
                );
            });
            ui.weak(crate::change_groups::rules_summary(text));
        }
        Dialog::Merge { target, mode } => {
            let cur = snapshot.and_then(|s| s.head.branch.clone()).unwrap_or_else(|| "HEAD".into());
            ui.label(format!("Merge {target} into {cur}."));
            ui.radio_value(mode, MergeMode::Default, "Default (fast-forward if possible)");
            ui.radio_value(mode, MergeMode::NoFastForward, "Always create a merge commit (--no-ff)");
            ui.radio_value(mode, MergeMode::FastForwardOnly, "Fast-forward only (--ff-only)");
            ui.radio_value(mode, MergeMode::Squash, "Squash (stage changes, don't commit)");
        }
        Dialog::Rebase { onto, autostash } => {
            let cur = snapshot.and_then(|s| s.head.branch.clone()).unwrap_or_else(|| "HEAD".into());
            ui.label(format!("Replay commits of {cur} on top of {onto}."));
            ui.checkbox(autostash, "Stash local changes automatically (--autostash)");
        }
        Dialog::Reset { mode, .. } => {
            let cur = snapshot.and_then(|s| s.head.branch.clone()).unwrap_or_else(|| "HEAD".into());
            ui.label(format!("Move {cur} to this commit."));
            ui.radio_value(mode, ResetMode::Soft, "Soft — keep index and working tree");
            ui.radio_value(mode, ResetMode::Mixed, "Mixed — keep working tree, reset index");
            ui.radio_value(mode, ResetMode::Hard, "Hard — discard all local changes");
            if *mode == ResetMode::Hard {
                ui.colored_label(theme::ERROR, "Uncommitted changes will be lost.");
            }
        }
        Dialog::CreateTag { label, name, message, .. } => {
            ui.label(format!("Tag commit {label}"));
            focus(text_row(ui, "Tag name", name, "v1.0.0"));
            ui.label("Message (optional; makes an annotated tag)");
            ui.add(egui::TextEdit::multiline(message).desired_rows(3).desired_width(f32::INFINITY));
        }
        Dialog::Stash { message, include_untracked, keep_index } => {
            focus(text_row(ui, "Message (optional)", message, "work in progress"));
            ui.checkbox(include_untracked, "Include untracked files");
            ui.checkbox(keep_index, "Keep staged changes in the index");
        }
        Dialog::AddWorktree { path, mode, branch, start } => {
            ui.horizontal(|ui| {
                ui.label("Folder");
                if ui.button("Browse…").clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    *path = p.to_string_lossy().into_owned();
                }
            });
            ui.add(egui::TextEdit::singleline(path).desired_width(f32::INFINITY).hint_text("/path/to/new/worktree"));
            ui.horizontal(|ui| {
                for m in WorktreeMode::ALL {
                    ui.radio_value(mode, m, m.label());
                }
            });
            match mode {
                WorktreeMode::NewBranch => {
                    text_row(ui, "New branch name", branch, "feature/x");
                    text_row(ui, "Start point (optional)", start, "HEAD");
                }
                WorktreeMode::Existing => {
                    let (local, remote) = worktree_branch_choices(snapshot);
                    ui.label("Branch");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(branch)
                                .desired_width(300.0)
                                .hint_text("feature/x or origin/feature/x"),
                        );
                        ui.menu_button(egui_phosphor::regular::CARET_DOWN, |ui| {
                            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                                for (title, names) in [("Local", &local), ("Remote", &remote)] {
                                    if names.is_empty() {
                                        continue;
                                    }
                                    ui.label(crate::theme::section_title(title));
                                    for b in names {
                                        if ui.selectable_label(branch == b, b).clicked() {
                                            *branch = b.clone();
                                            ui.close();
                                        }
                                    }
                                }
                            });
                        })
                        .response
                        .on_hover_text("Choose a branch");
                    });
                    ui.weak("Type or paste any branch name. A remote branch is fetched if needed and checked out as a local branch that tracks it.");
                }
                WorktreeMode::Detached => {
                    text_row(ui, "Commit", start, "HEAD");
                }
            }
        }
        Dialog::RemoveWorktree { path, force } => {
            ui.label(format!("Remove the worktree at {}?", path.display()));
            ui.checkbox(force, "Force (discard uncommitted changes in it)");
        }
        Dialog::LockWorktree { reason, .. } => focus(text_row(ui, "Reason (optional)", reason, "on removable drive")),
        Dialog::AddRemote { name, url } => {
            focus(text_row(ui, "Name", name, "origin"));
            text_row(ui, "URL", url, "https://github.com/user/repo.git");
        }
        Dialog::AddSubmodule { url, path } => {
            focus(text_row(ui, "URL", url, "https://github.com/user/library.git"));
            let hint = submodule_path_from_url(url);
            text_row(ui, "Path", path, if hint.is_empty() { "folder inside this repository" } else { &hint });
            ui.weak("Clones it into the folder, with its own submodules, and stages it. Commit to record it.");
        }
        Dialog::RenameRemote { new, .. } => focus(text_row(ui, "New name", new, "")),
        Dialog::Undo { entry, plan } => {
            ui.label(if entry.redo { "Redoing this will:" } else { "Undoing this will:" });
            for c in &plan.changes {
                ui.label(format!("  •  {c}"));
            }
            if plan.touches_files {
                ui.weak("Files go back to how they were. Redo brings this back.");
            }
            if !plan.pushed_to.is_empty() {
                ui.add_space(4.0);
                ui.colored_label(
                    theme::WARNING,
                    format!(
                        "{}  {} already {} commits this takes off the branch. If you push the branch afterwards, \
                         the push needs force (Gitout offers it when the push is refused).",
                        egui_phosphor::regular::WARNING,
                        plan.pushed_to.join(", "),
                        if plan.pushed_to.len() == 1 { "has" } else { "have" }
                    ),
                );
            }
        }
        Dialog::Uncommit { commit, summary, pushed_to } => {
            ui.label("Undo this commit? Its changes go back to the staged files, and its message to the commit box.");
            ui.label(RichText::new(format!("{} {summary}", &commit[..commit.len().min(7)])).monospace().weak());
            ui.weak("Staged and unstaged changes you have now are kept.");
            if !pushed_to.is_empty() {
                ui.add_space(4.0);
                ui.colored_label(
                    theme::WARNING,
                    format!(
                        "{}  Already pushed to {}. If you commit again, the next push needs force (Gitout offers \
                         it when the push is refused). Anyone else with it will have to reset their copy.",
                        egui_phosphor::regular::WARNING,
                        pushed_to.join(", ")
                    ),
                );
            }
        }
        Dialog::Squash { lines, message, pushed_to, .. } => {
            ui.label("These commits become one commit, with the files of the newest and the author of the oldest:");
            egui::ScrollArea::vertical().max_height(110.0).id_salt("squash_commits").show(ui, |ui| {
                for l in lines.iter() {
                    ui.label(RichText::new(l).monospace().weak());
                }
            });
            ui.add_space(6.0);
            ui.label("Message of the squashed commit");
            let r = ui.add(
                egui::TextEdit::multiline(message)
                    .desired_rows(12)
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace),
            );
            if !ui.memory(|m| m.focused().is_some()) {
                r.request_focus();
            }
            ui.weak("Enter starts a new line. The commits after these are kept, on top of the squashed one.");
            if !pushed_to.is_empty() {
                ui.add_space(4.0);
                ui.colored_label(
                    theme::WARNING,
                    format!(
                        "{}  Already pushed to {}. Squashing rewrites those commits, so the next push needs force \
                         (Gitout offers it when the push is refused). Anyone else with them will have to reset \
                         their copy.",
                        egui_phosphor::regular::WARNING,
                        pushed_to.join(", ")
                    ),
                );
            }
        }
        Dialog::Push { remote, branch, set_upstream, force } => {
            let remotes: Vec<String> =
                snapshot.map(|s| s.remotes.iter().map(|r| r.name.clone()).collect()).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label("Remote");
                egui::ComboBox::from_id_salt("push_remote").selected_text(remote.as_str()).show_ui(ui, |ui| {
                    for r in remotes {
                        ui.selectable_value(remote, r.clone(), r);
                    }
                });
            });
            text_row(ui, "Branch", branch, "");
            ui.checkbox(set_upstream, "Set as upstream (-u)");
            ui.add_space(4.0);
            ui.label("Force");
            ui.radio_value(force, PushForce::No, "No: only add commits");
            ui.radio_value(
                force,
                PushForce::WithLease,
                "With lease: replace commits you have fetched (after a rebase or amend)",
            )
            .on_hover_text("git push --force-with-lease: refused if someone pushed since your last fetch");
            ui.radio_value(force, PushForce::Force, "Force: replace whatever the remote has")
                .on_hover_text("git push --force: commits on the remote that you do not have are lost");
        }
        Dialog::CheckoutDirty { target } => {
            ui.label(format!("You have uncommitted changes. How do you want to check out {}?", short_target(target)));
            if ui.button("Stash changes, then checkout").clicked() {
                return Some(vec![Action::Run(Op::StashAndCheckout { target: target.clone() })]);
            }
        }
        Dialog::CheckoutRemote { local_name, .. } => focus(text_row(ui, "Local branch name", local_name, "")),
        Dialog::SetUpstream { upstream, .. } => {
            let candidates: Vec<String> = snapshot
                .map(|s| s.remotes.iter().flat_map(|r| r.branches.iter().map(|b| b.name.clone())).collect())
                .unwrap_or_default();
            egui::ComboBox::from_id_salt("upstream")
                .selected_text(if upstream.is_empty() { "(none)" } else { upstream.as_str() })
                .width(300.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(upstream, String::new(), "(none)");
                    for c in candidates {
                        ui.selectable_value(upstream, c.clone(), c);
                    }
                });
        }
        Dialog::DeleteBranch { name, force } => {
            ui.label(format!("Delete local branch {name}?"));
            ui.checkbox(force, "Force delete even if not fully merged (-D)");
        }
        Dialog::DeleteBranches { names, force } => {
            ui.label(format!("Delete these {} local branches?", names.len()));
            egui::ScrollArea::vertical().max_height(160.0).id_salt("delete_branches").show(ui, |ui| {
                for n in names.iter() {
                    ui.label(RichText::new(format!("  •  {n}")).monospace());
                }
            });
            ui.checkbox(force, "Force delete even if not fully merged (-D)");
            if !*force {
                ui.weak("Branches that are not fully merged are kept, and the others deleted.");
            }
            ui.weak("Undo (Ctrl+Z) brings them back.");
        }
    }
    None
}

/// Keeps what a submitted dialog chose that the next one should start with: the Add worktree mode.
pub fn remember_choices(dialog: &Dialog, settings: &mut crate::settings::Settings) {
    if let Dialog::AddWorktree { mode, .. } = dialog {
        settings.worktree_mode = *mode;
    }
}

/// Branches offered for a new worktree: local ones not checked out here, and remote ones.
fn worktree_branch_choices(snapshot: Option<&RepoSnapshot>) -> (Vec<String>, Vec<String>) {
    let Some(s) = snapshot else { return Default::default() };
    let local = s.branches.iter().filter(|b| !b.is_head).map(|b| b.name.clone()).collect();
    let remote = s.remotes.iter().flat_map(|r| r.branches.iter()).map(|b| b.name.clone()).collect();
    (local, remote)
}

fn short_target(t: &str) -> &str {
    if t.len() == 40 { &t[..7] } else { t }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn new_group_shows_its_tab_like_a_new_repository_tab() {
        let d = Dialog::NewGroup { paths: vec!["a.rs".into()], name: " Back end ".into(), suggestions: vec![] };
        match d.submit().unwrap().as_slice() {
            [
                Action::EditGroups(GroupEdit::Assign { paths, group: Some(g) }),
                Action::SetFilePicks(none),
                Action::ShowGroup(Some(shown)),
            ] => {
                assert_eq!(
                    (paths.as_slice(), g.as_str(), shown.as_str()),
                    (&["a.rs".to_string()][..], "Back end", "Back end")
                );
                assert!(none.is_empty());
            }
            other => panic!("{other:?}"),
        }
        let empty = Dialog::NewGroup { paths: vec![], name: "DB".into(), suggestions: vec![] };
        assert!(matches!(empty.submit().unwrap()[0], Action::EditGroups(GroupEdit::Add(_))));
        let bad = Dialog::NewGroup { paths: vec![], name: "[x]".into(), suggestions: vec![] };
        assert!(bad.submit().is_err());
        let rename = Dialog::RenameGroup { old: "DB".into(), new: "Database".into() };
        assert!(matches!(rename.submit().unwrap().as_slice(), [_, Action::ShowGroup(Some(n))] if n == "Database"));
    }

    fn op(d: &Dialog) -> Op {
        match d.submit().unwrap().as_slice() {
            [Action::Run(op)] => op.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn deleting_several_branches_is_one_op() {
        let d = Dialog::DeleteBranches { names: vec!["a".into(), "b".into()], force: true };
        assert!(matches!(op(&d), Op::DeleteBranches { names, force: true } if names == ["a", "b"]));
        assert_eq!(d.title(), "Delete 2 branches");
        assert!(d.is_dangerous());
    }

    #[test]
    fn uncommit_runs_on_the_checked_commit() {
        let d = Dialog::Uncommit { commit: "abc1234def".into(), summary: "s".into(), pushed_to: vec![] };
        assert!(matches!(op(&d), Op::Uncommit { commit } if commit == "abc1234def"));
        assert_eq!(d.primary_label(), "Uncommit");
        assert!(!d.is_dangerous(), "nothing is lost: the changes stay staged");
    }

    #[test]
    fn ref_name_validation() {
        assert!(validate_ref_name("feature/x").is_ok());
        assert!(validate_ref_name("").is_err());
        assert!(validate_ref_name("bad name").is_err());
        assert!(validate_ref_name("a..b").is_err());
        assert!(validate_ref_name("x.lock").is_err());
    }

    #[test]
    fn create_branch_trims_and_validates() {
        let d = Dialog::CreateBranch {
            start: Some("abc".into()),
            start_label: "abc".into(),
            name: " feat ".into(),
            checkout: true,
        };
        assert_eq!(op(&d), Op::CreateBranch { name: "feat".into(), start: Some("abc".into()), checkout: true });
        let bad =
            Dialog::CreateBranch { start: None, start_label: String::new(), name: "no way".into(), checkout: false };
        assert!(bad.submit().is_err());
    }

    #[test]
    fn tag_message_optional() {
        let d =
            Dialog::CreateTag { target: "HEAD".into(), label: String::new(), name: "v1".into(), message: "  ".into() };
        assert_eq!(op(&d), Op::CreateTag { name: "v1".into(), target: "HEAD".into(), message: None });
    }

    #[test]
    fn the_worktree_mode_used_is_remembered() {
        let mut settings = Settings::default();
        assert_eq!(settings.worktree_mode, WorktreeMode::NewBranch, "new branch the first time");
        let d = |mode| Dialog::AddWorktree { path: "/tmp/wt".into(), mode, branch: "b".into(), start: String::new() };
        remember_choices(&d(WorktreeMode::Existing), &mut settings);
        assert_eq!(settings.worktree_mode, WorktreeMode::Existing);
        let back: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(back.worktree_mode, WorktreeMode::Existing, "kept across restarts");
        remember_choices(
            &Dialog::Stash { message: String::new(), include_untracked: false, keep_index: false },
            &mut settings,
        );
        assert_eq!(settings.worktree_mode, WorktreeMode::Existing, "other dialogs leave it");
        remember_choices(&d(WorktreeMode::NewBranch), &mut settings);
        assert_eq!(settings.worktree_mode, WorktreeMode::NewBranch);
    }

    #[test]
    fn worktree_kinds() {
        let mut d = Dialog::AddWorktree {
            path: "/tmp/wt".into(),
            mode: WorktreeMode::NewBranch,
            branch: "wt".into(),
            start: String::new(),
        };
        assert_eq!(
            op(&d),
            Op::AddWorktree {
                path: "/tmp/wt".into(),
                kind: WorktreeKind::NewBranch { name: "wt".into(), start: None }
            }
        );
        if let Dialog::AddWorktree { mode, .. } = &mut d {
            *mode = WorktreeMode::Detached;
        }
        assert_eq!(
            op(&d),
            Op::AddWorktree { path: "/tmp/wt".into(), kind: WorktreeKind::Detached { commit: "HEAD".into() } }
        );
        let empty = Dialog::AddWorktree {
            path: " ".into(),
            mode: WorktreeMode::Existing,
            branch: "x".into(),
            start: String::new(),
        };
        assert!(empty.submit().is_err());
    }

    /// Draws `dialog` in a window of `size` (screen pixels) at `scale`; panics if anything shown leaves the
    /// window, or if a button is not fully in view.
    pub(crate) fn assert_fits(
        name: &str,
        size: egui::Vec2,
        scale: f32,
        buttons: &[&str],
        mut draw: impl FnMut(&egui::Context),
    ) {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size / scale);
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let at = format!("{name} in {}x{} at {scale}", size.x, size.y);
        // a few frames: sizes measured in one frame are used in the next
        for frame in 0..4 {
            let mut out = ctx.run_ui(input.clone(), |ui| draw(ui.ctx()));
            out.textures_delta.clear();
            if frame < 3 {
                continue;
            }
            for c in &out.shapes {
                let shown = c.shape.visual_bounding_rect().intersect(c.clip_rect);
                if shown.is_positive() {
                    assert!(screen.expand(0.5).contains_rect(shown), "{at}: {shown:?} is outside {screen:?}");
                }
            }
            for b in buttons {
                let (rect, clip) = out
                    .shapes
                    .iter()
                    .find_map(|c| match &c.shape {
                        egui::Shape::Text(t) if t.galley.text() == *b => {
                            Some((egui::Rect::from_min_size(t.pos, t.galley.size()), c.clip_rect))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{at}: the {b} button is not shown"));
                assert!(
                    clip.contains_rect(rect) && screen.contains_rect(rect),
                    "{at}: {b} at {rect:?}, shown {clip:?}"
                );
            }
        }
    }

    #[test]
    fn dialogs_fit_in_small_windows() {
        let squash = || Dialog::Squash {
            commits: (0..30).map(|i| format!("{i:040}")).collect(),
            lines: (0..30).map(|i| format!("{i:07}  Commit number {i}")).collect(),
            message: (0..40).map(|i| format!("line {i}\n")).collect(),
            pushed_to: vec!["origin/main".into(), "upstream/main".into()],
        };
        let rules = || Dialog::GroupRules { text: crate::change_groups::RULES_EXAMPLE.repeat(4) };
        for (size, scale) in
            [((1280.0, 720.0), 1.0), ((1280.0, 720.0), 1.15), ((1000.0, 560.0), 1.5), ((420.0, 360.0), 1.0)]
        {
            let size = egui::Vec2::from(size);
            for (name, make, primary) in
                [("squash", &squash as &dyn Fn() -> Dialog, "Squash"), ("rules", &rules, "Save")]
            {
                let mut d = make();
                assert_fits(name, size, scale, &[primary, "Cancel"], |ctx| {
                    show(&mut d, ctx, None);
                });
            }
        }
    }

    #[test]
    fn squash_needs_a_message_and_keeps_it_as_typed() {
        let d = Dialog::Squash {
            commits: vec!["a".into(), "b".into()],
            lines: vec![],
            message: "One\n\nTwo\n".into(),
            pushed_to: vec![],
        };
        assert_eq!(op(&d), Op::Squash { commits: vec!["a".into(), "b".into()], message: "One\n\nTwo\n".into() });
        let empty = Dialog::Squash {
            commits: vec!["a".into(), "b".into()],
            lines: vec![],
            message: " \n ".into(),
            pushed_to: vec![],
        };
        assert!(empty.submit().is_err());
        assert_eq!(d.title(), "Squash 2 commits");
    }

    #[test]
    fn add_submodule_defaults_the_path_to_the_repository_name() {
        let d = Dialog::AddSubmodule { url: " https://host/team/lib.git ".into(), path: String::new() };
        assert_eq!(op(&d), Op::AddSubmodule { url: "https://host/team/lib.git".into(), path: "lib".into() });
        let d = Dialog::AddSubmodule { url: "git@host:team/lib".into(), path: " vendor/lib ".into() };
        assert_eq!(op(&d), Op::AddSubmodule { url: "git@host:team/lib".into(), path: "vendor/lib".into() });
        assert!(Dialog::AddSubmodule { url: " ".into(), path: "x".into() }.submit().is_err());
        assert!(Dialog::AddSubmodule { url: "/".into(), path: String::new() }.submit().is_err());
    }

    #[test]
    fn upstream_empty_means_unset() {
        let d = Dialog::SetUpstream { branch: "main".into(), upstream: String::new() };
        assert_eq!(op(&d), Op::SetUpstream { branch: "main".into(), upstream: None });
    }

    #[test]
    fn danger_flags() {
        assert!(Dialog::Reset { target: "x".into(), label: "x".into(), mode: ResetMode::Hard }.is_dangerous());
        assert!(!Dialog::Reset { target: "x".into(), label: "x".into(), mode: ResetMode::Soft }.is_dangerous());
    }
}
