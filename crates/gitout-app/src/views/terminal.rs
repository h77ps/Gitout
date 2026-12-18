//! Terminal mode: a repository's terminal tabs, the shell dropdown, and the active terminal.

use std::path::Path;
use std::sync::Arc;

use egui::Ui;
use egui_phosphor::regular as icon;

use crate::settings::Settings;
use crate::terminal::session::{Session, Size};
use crate::terminal::shells::{self, ShellChoice};
use crate::terminal::view::{self, ViewState};
use crate::theme;

/// One terminal tab of a repository.
pub struct TerminalTab {
    pub session: Session,
    pub view: ViewState,
    /// Shown as "bash 2" unless renamed.
    pub number: usize,
    pub name: Option<String>,
    id: u64,
}

impl TerminalTab {
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| format!("{} {}", self.session.shell.label, self.number))
    }
}

/// A repository tab's terminals. They live on the repository tab, so switching to Changes or History
/// and back finds them as they were; dropping them ends their shells.
#[derive(Default)]
pub struct Terminals {
    pub tabs: Vec<TerminalTab>,
    pub active: usize,
    next_id: u64,
    /// Installed shells, looked up once.
    shells: Option<Vec<ShellChoice>>,
    /// The terminal tab being renamed and the name typed so far.
    renaming: Option<(usize, String)>,
    /// Editing a custom shell command in the dropdown.
    custom: Option<String>,
    /// Why the last terminal could not start.
    pub error: Option<String>,
    /// Frame this was last drawn, to notice coming back to Terminal mode.
    last_pass: u64,
}

impl Terminals {
    pub fn shells(&mut self) -> &[ShellChoice] {
        self.shells.get_or_insert_with(shells::available)
    }

    /// Starts `shell` in `cwd` as a new tab and makes it active.
    pub fn open(&mut self, shell: &ShellChoice, cwd: &Path, ctx: &egui::Context) {
        let c = ctx.clone();
        match Session::spawn(shell, cwd, Size { cols: 80, lines: 24 }, Arc::new(move || c.request_repaint())) {
            Ok(session) => {
                let number = (1..)
                    .find(|n| !self.tabs.iter().any(|t| t.session.shell.label == shell.label && t.number == *n))
                    .unwrap_or(1);
                self.next_id += 1;
                let mut view = ViewState::default();
                view.focus_next = true;
                self.tabs.push(TerminalTab { session, view, number, name: None, id: self.next_id });
                self.active = self.tabs.len() - 1;
                self.error = None;
            }
            Err(e) => self.error = Some(format!("Could not start {}: {e}", shell.command())),
        }
    }

    pub fn close(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.tabs.remove(i);
            if self.active > i || self.active >= self.tabs.len() {
                self.active = self.active.saturating_sub(1);
            }
            self.renaming = None;
        }
    }

    /// Starts the same shell again in place of tab `i`, keeping its name and number.
    fn restart(&mut self, i: usize, cwd: &Path, ctx: &egui::Context) {
        let Some(old) = self.tabs.get(i) else { return };
        let (shell, name, number) = (old.session.shell.clone(), old.name.clone(), old.number);
        self.open(&shell, cwd, ctx);
        if self.error.is_none() {
            let mut new = self.tabs.pop().expect("just opened");
            new.name = name;
            new.number = number;
            self.tabs[i] = new;
            self.active = i;
        }
    }
}

/// What the tab strip asked for this frame.
enum TabAction {
    Select(usize),
    Close(usize),
    CloseOthers(usize),
    Restart(usize),
    New,
}

pub fn show(ui: &mut Ui, terminals: &mut Terminals, cwd: &Path, settings: &mut Settings) {
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    let came_back = terminals.last_pass + 1 < pass;
    terminals.last_pass = pass;
    if terminals.tabs.is_empty() && terminals.error.is_none() {
        let shell = shells::preferred(&settings.terminal_shell, terminals.shells());
        terminals.open(&shell, cwd, &ctx);
    }
    if came_back && let Some(t) = terminals.tabs.get_mut(terminals.active) {
        t.view.focus_next = true;
    }

    let mut action = None;
    egui::Panel::top("terminal_tabs").frame(theme::sidebar_frame(ui)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                shell_dropdown(ui, terminals, settings);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    egui::ScrollArea::horizontal().id_salt("terminal_tab_scroll").show(ui, |ui| {
                        ui.horizontal(|ui| action = tab_strip(ui, terminals));
                    });
                });
            });
        });
    });
    match action {
        Some(TabAction::Select(i)) => {
            terminals.active = i;
            terminals.tabs[i].view.focus_next = true;
        }
        Some(TabAction::Close(i)) => terminals.close(i),
        Some(TabAction::CloseOthers(i)) => {
            let keep = terminals.tabs.remove(i);
            terminals.tabs = vec![keep];
            terminals.active = 0;
        }
        Some(TabAction::Restart(i)) => terminals.restart(i, cwd, &ctx),
        Some(TabAction::New) => {
            let shell = shells::preferred(&settings.terminal_shell, terminals.shells());
            terminals.open(&shell, cwd, &ctx);
        }
        None => {}
    }

    egui::CentralPanel::no_frame().show(ui, |ui| {
        if let Some(err) = terminals.error.clone() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.colored_label(theme::DANGER, err);
                if ui.button("Try again").clicked() {
                    terminals.error = None;
                }
            });
            ui.weak("Choose another shell from the Shell menu above, or type a command with Custom….");
            if terminals.tabs.is_empty() {
                return;
            }
        }
        let active = terminals.active.min(terminals.tabs.len().saturating_sub(1));
        let Some(t) = terminals.tabs.get_mut(active) else { return };
        let mut restart = false;
        let mut close = false;
        if let Some(code) = t.session.exited() {
            egui::Panel::bottom("terminal_exited").show(ui, |ui| {
                ui.horizontal(|ui| {
                    let how = code.map(|c| format!(" with code {c}")).unwrap_or_default();
                    ui.label(format!("{}  The shell exited{how}.", icon::INFO));
                    restart = ui.button("Restart").clicked();
                    close = ui.button("Close").clicked();
                });
            });
        }
        let id = ui.make_persistent_id(("terminal", t.id));
        view::show(ui, &mut t.session, &mut t.view, id);
        if restart {
            terminals.restart(active, cwd, &ctx);
        } else if close {
            terminals.close(active);
        }
    });
}

fn tab_strip(ui: &mut Ui, terminals: &mut Terminals) -> Option<TabAction> {
    let mut action = None;
    let count = terminals.tabs.len();
    for i in 0..count {
        let t = &terminals.tabs[i];
        let selected = i == terminals.active;
        if let Some((at, name)) = &mut terminals.renaming
            && *at == i
        {
            let r = ui.add(egui::TextEdit::singleline(name).desired_width(120.0));
            r.request_focus();
            if r.lost_focus() {
                let name = name.trim().to_string();
                terminals.tabs[i].name = (!name.is_empty()).then_some(name);
                terminals.renaming = None;
                terminals.tabs[i].view.focus_next = true;
            }
            continue;
        }
        let exited = t.session.exited().is_some();
        let text = format!("{}  {}", if exited { icon::PROHIBIT } else { icon::TERMINAL_WINDOW }, t.label());
        let r = ui.add(egui::Button::selectable(selected, text));
        let tip = match (t.session.title(), exited) {
            (_, true) => "The shell has exited".to_string(),
            (Some(title), _) => format!("{title}\n{}", t.session.shell.command()),
            (None, _) => t.session.shell.command(),
        };
        let r = r.on_hover_text(tip);
        if r.clicked() {
            action = Some(TabAction::Select(i));
        }
        if r.middle_clicked() {
            action = Some(TabAction::Close(i));
        }
        r.context_menu(|ui| {
            if ui.button("Rename…").clicked() {
                terminals.renaming = Some((i, terminals.tabs[i].label()));
                ui.close();
            }
            if ui.button("Restart").on_hover_text("End this shell and start a new one").clicked() {
                action = Some(TabAction::Restart(i));
                ui.close();
            }
            ui.separator();
            if ui.button("Close").clicked() {
                action = Some(TabAction::Close(i));
                ui.close();
            }
            if ui.add_enabled(count > 1, egui::Button::new("Close others")).clicked() {
                action = Some(TabAction::CloseOthers(i));
                ui.close();
            }
        });
        if ui.add(theme::tool_button(icon::X, "").small()).on_hover_text("Close this terminal").clicked() {
            action = Some(TabAction::Close(i));
        }
        ui.add_space(6.0);
    }
    if ui.add(theme::tool_button(icon::PLUS, "")).on_hover_text("New terminal").clicked() {
        action = Some(TabAction::New);
    }
    action
}

fn shell_dropdown(ui: &mut Ui, terminals: &mut Terminals, settings: &mut Settings) {
    let available = terminals.shells().to_vec();
    let current = shells::preferred(&settings.terminal_shell, &available);
    if let Some(custom) = &mut terminals.custom {
        let r = ui.add(
            egui::TextEdit::singleline(custom).hint_text("command, e.g. nu or /bin/bash --login").desired_width(220.0),
        );
        r.request_focus();
        if r.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !custom.trim().is_empty() {
                settings.terminal_shell = custom.trim().to_string();
            }
            terminals.custom = None;
        }
        return;
    }
    egui::ComboBox::from_id_salt("terminal_shell")
        .selected_text(format!("{}  {}", icon::TERMINAL, current.label))
        .show_ui(ui, |ui| {
            for s in &available {
                let selected = s.command() == current.command();
                if ui.selectable_label(selected, &s.label).on_hover_text(s.command()).clicked() {
                    settings.terminal_shell = s.command();
                }
            }
            ui.separator();
            if ui.selectable_label(!available.iter().any(|s| s.command() == current.command()), "Custom…").clicked() {
                terminals.custom = Some(settings.terminal_shell.clone());
            }
        })
        .response
        .on_hover_text("The shell new terminals run (remembered)");
    ui.weak("Shell");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn draws_terminals_and_keeps_them_when_hidden() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::default();
        let mut settings = Settings { terminal_shell: "/bin/sh".into(), ..Settings::default() };
        for _ in 0..2 {
            let mut out = ctx.run_ui(Default::default(), |ui| show(ui, &mut terminals, dir.path(), &mut settings));
            out.textures_delta.clear();
        }
        assert_eq!(terminals.tabs.len(), 1, "opening Terminal mode starts one");
        assert_eq!(terminals.tabs[0].label(), "sh 1");
        terminals.open(&shells::preferred("/bin/sh", &[]), dir.path(), &ctx);
        assert_eq!((terminals.tabs.len(), terminals.active, terminals.tabs[1].label().as_str()), (2, 1, "sh 2"));
        // not drawn for a while (another mode), then drawn again: the same sessions
        let first = terminals.tabs[0].id;
        let mut out = ctx.run_ui(Default::default(), |ui| show(ui, &mut terminals, dir.path(), &mut settings));
        out.textures_delta.clear();
        assert_eq!(terminals.tabs[0].id, first);
        terminals.close(1);
        assert_eq!((terminals.tabs.len(), terminals.active), (1, 0));
    }

    #[cfg(unix)]
    #[test]
    fn the_mouse_wheel_scrolls_back_in_terminal_mode() {
        use std::time::{Duration, Instant};
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut terminals = Terminals::default();
        let mut settings = Settings::default();
        let script = "i=0; while [ $i -lt 100 ]; do echo line$i; i=$((i+1)); done; sleep 5";
        let shell =
            ShellChoice { label: "sh".into(), program: "/bin/sh".into(), args: vec!["-c".into(), script.into()] };
        terminals.open(&shell, dir.path(), &ctx);
        let mut frame = |terminals: &mut Terminals, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 500.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| show(ui, terminals, dir.path(), &mut settings));
            out.textures_delta.clear();
        };
        let start = Instant::now();
        while !terminals.tabs[0].session.screen_text().contains("line99") {
            frame(&mut terminals, vec![]);
            assert!(start.elapsed() < Duration::from_secs(10), "no output");
            std::thread::sleep(Duration::from_millis(20));
        }
        let over = egui::Event::PointerMoved(egui::pos2(400.0, 300.0));
        frame(&mut terminals, vec![over.clone()]);
        for _ in 0..10 {
            let wheel = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, 3.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            };
            frame(&mut terminals, vec![over.clone(), wheel]);
        }
        for _ in 0..30 {
            frame(&mut terminals, vec![]);
        }
        let back = terminals.tabs[0].session.term.lock().grid().display_offset();
        assert!(back > 0, "the wheel did not scroll back");
    }

    #[test]
    fn a_shell_that_cannot_start_reports_why() {
        let ctx = egui::Context::default();
        let mut terminals = Terminals::default();
        let missing = ShellChoice { label: "nope".into(), program: "/no/such/shell".into(), args: vec![] };
        terminals.open(&missing, Path::new("."), &ctx);
        // on Unix the program fails in the child after the fork, so it may start and exit at once
        assert!(terminals.error.is_some() || terminals.tabs.len() == 1);
    }
}
