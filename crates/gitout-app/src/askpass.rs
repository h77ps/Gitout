//! `GIT_ASKPASS` / `SSH_ASKPASS` support: git runs this executable with the
//! prompt as its argument; we show a small dialog and print the answer.

use std::path::Path;
use std::sync::{Arc, Mutex};

use gitout_core::Repo;

pub const ASKPASS_ENV: &str = "GITOUT_ASKPASS";

/// Points git and ssh at this executable for credential prompts.
pub fn configure(repo: &mut Repo, exe: &Path) {
    let exe = exe.to_string_lossy().into_owned();
    repo.set_env("GIT_ASKPASS", exe.clone());
    repo.set_env("SSH_ASKPASS", exe);
    repo.set_env("SSH_ASKPASS_REQUIRE", "force");
    repo.set_env(ASKPASS_ENV, "1");
}

/// Whether the prompt asks for something that should be masked.
pub fn prompt_is_secret(prompt: &str) -> bool {
    let p = prompt.to_lowercase();
    !(p.starts_with("username") || p.contains("(yes/no") || p.contains("continue connecting"))
}

/// Runs the askpass dialog if this process was started as askpass helper.
/// Returns the process exit code.
pub fn run_if_requested(args: &[String]) -> Option<i32> {
    if std::env::var(ASKPASS_ENV).ok().as_deref() != Some("1") {
        return None;
    }
    let prompt = args.get(1).cloned().unwrap_or_else(|| "Password:".into());
    let secret = prompt_is_secret(&prompt);
    let answer: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let out = answer.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([440.0, 150.0])
            .with_resizable(false)
            .with_always_on_top()
            .with_title("Gitout — Git credentials"),
        persist_window: false,
        ..Default::default()
    };
    let mut input = String::new();
    let mut focused = false;
    let res = eframe::run_ui_native("Gitout askpass", options, move |ui, _frame| {
        egui::CentralPanel::default_margins().show(ui, |ui| {
            ui.label(prompt.trim());
            let edit = ui.add(egui::TextEdit::singleline(&mut input).password(secret).desired_width(f32::INFINITY));
            if !focused {
                edit.request_focus();
                focused = true;
            }
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() || enter {
                    *out.lock().unwrap() = Some(input.clone());
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    });
    if res.is_err() {
        return Some(1);
    }
    match answer.lock().unwrap().take() {
        Some(a) => {
            println!("{a}");
            Some(0)
        }
        None => Some(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_detection() {
        assert!(prompt_is_secret("Password for 'https://x@github.com': "));
        assert!(prompt_is_secret("Enter passphrase for key '/home/a/.ssh/id_ed25519': "));
        assert!(!prompt_is_secret("Username for 'https://github.com': "));
        assert!(!prompt_is_secret("Are you sure you want to continue connecting (yes/no/[fingerprint])?"));
    }
}
