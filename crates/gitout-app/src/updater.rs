//! The update check in the app: run on startup and from About, the window offering a new version,
//! and installing it in the background. The network and file work is in [`crate::update`].

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

use egui::{RichText, Ui};

use crate::settings::Settings;
use crate::theme;
use crate::update::{self, Release, Target};

/// What to start once Gitout has closed, after an update: set by Restart now, read by `main`.
pub static RESTART: Mutex<Option<PathBuf>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    Checking {
        manual: bool,
    },
    /// Only after a check from About.
    UpToDate,
    Available(Release),
    Installing(Release),
    Installed {
        version: String,
        run: PathBuf,
    },
    Failed {
        error: String,
        page: String,
    },
}

enum Msg {
    Checked { result: Result<Release, String>, manual: bool },
    Installed { version: String, result: Result<PathBuf, String> },
}

pub struct Updater {
    pub state: State,
    /// The update window is showing.
    pub window: bool,
    rx: Option<Receiver<Msg>>,
    api: String,
    /// Replaced by the tests; otherwise the running copy.
    target: Option<Target>,
}

impl Default for Updater {
    fn default() -> Self {
        Updater { state: State::Idle, window: false, rx: None, api: update::API.to_string(), target: None }
    }
}

impl Updater {
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Checking { .. } | State::Installing(_))
    }

    /// Asks GitHub for the latest release in the background. `manual` checks (from About or Settings)
    /// also report "up to date" and errors, and offer a version the user skipped.
    pub fn check(&mut self, manual: bool, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        self.state = State::Checking { manual };
        let (tx, rx) = channel();
        let (api, ctx) = (self.api.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = update::fetch_latest(&api).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Checked { result, manual });
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    /// Downloads and installs `release` in the background.
    pub fn install(&mut self, release: Release, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let target = self.target.clone();
        let version = release.version.clone();
        self.state = State::Installing(release.clone());
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let target = match target {
                    Some(t) => t,
                    None => Target::current()?,
                };
                let (name, bytes) = update::download(&release)?;
                log::info!("Installing Gitout {} from {name}", release.version);
                update::install(&name, &bytes, &target)
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Installed { version, result });
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    /// Takes in what a background check or install found.
    pub fn poll(&mut self, settings: &Settings) {
        let Some(msg) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.rx = None;
        match msg {
            Msg::Checked { result: Ok(r), manual } => {
                let newer = update::is_newer(update::current(), &r.version);
                log::info!("Update check: latest release is {} (running {})", r.version, update::current());
                if newer && (manual || settings.skipped_version != r.version) {
                    self.state = State::Available(r);
                    self.window = true;
                } else {
                    self.state = if manual { State::UpToDate } else { State::Idle };
                }
            }
            Msg::Checked { result: Err(e), manual } => {
                log::warn!("Update check failed: {e}");
                self.state =
                    if manual { State::Failed { error: e, page: update::RELEASES_PAGE.into() } } else { State::Idle };
            }
            Msg::Installed { version, result: Ok(run) } => {
                log::info!("Installed Gitout {version} at {}", run.display());
                self.state = State::Installed { version, run };
                self.window = true;
            }
            Msg::Installed { version: _, result: Err(e) } => {
                log::error!("Update failed: {e}");
                let page = match &self.state {
                    State::Installing(r) => r.page.clone(),
                    _ => update::RELEASES_PAGE.into(),
                };
                self.state = State::Failed { error: e, page };
                self.window = true;
            }
        }
    }

    /// The window offering, installing or reporting an update.
    pub fn window_ui(&mut self, ctx: &egui::Context, settings: &mut Settings) {
        if !self.window {
            return;
        }
        let mut open = true;
        let mut next = None;
        let window = egui::Window::new("Update Gitout").open(&mut open).collapsible(false).resizable(false);
        theme::fit_window(window, ctx).show(ctx, |ui| {
            ui.set_max_width(440.0);
            match &self.state {
                State::Available(r) => {
                    ui.heading(format!("Gitout {} is available", r.version));
                    ui.label(format!("You have {}.", update::current()));
                    if !r.notes.is_empty() {
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            ui.add(egui::Label::new(notes_text(&r.notes)).wrap());
                        });
                    }
                    ui.add_space(8.0);
                    if !r.installable() {
                        ui.weak(
                            "There is no download of this release for this computer: get it from the release page.",
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        if r.installable() {
                            let update = ui
                                .add(theme::primary_button(ui, "Update and restart"))
                                .on_hover_text("Download it, check it and replace this copy of Gitout");
                            if update.clicked() {
                                next = Some(Next::Install(r.clone()));
                            }
                        }
                        ui.hyperlink_to("Release page", &r.page);
                        if ui
                            .button("Skip this version")
                            .on_hover_text("Do not offer it again when Gitout starts")
                            .clicked()
                        {
                            settings.skipped_version = r.version.clone();
                            next = Some(Next::Close);
                        }
                        if ui.button("Not now").clicked() {
                            next = Some(Next::Close);
                        }
                    });
                }
                State::Installing(r) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Downloading and installing Gitout {}…", r.version));
                    });
                }
                State::Installed { version, run } => {
                    ui.heading(format!("Gitout {version} is installed"));
                    ui.label("Restart Gitout to use it. Your open tabs come back.");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary_button(ui, "Restart now")).clicked() {
                            next = Some(Next::Restart(run.clone()));
                        }
                        if ui.button("Later").on_hover_text("The new version starts next time").clicked() {
                            next = Some(Next::Close);
                        }
                    });
                }
                State::Failed { error, page } => {
                    ui.heading("Could not update Gitout");
                    ui.add(egui::Label::new(RichText::new(error).color(theme::ERROR)).wrap());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.hyperlink_to("Download it from the release page", page);
                        if ui.button("Close").clicked() {
                            next = Some(Next::Close);
                        }
                    });
                }
                _ => next = Some(Next::Close),
            }
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !self.busy() {
            next.get_or_insert(Next::Close);
        }
        match next {
            Some(Next::Install(r)) => self.install(r, ctx),
            Some(Next::Restart(run)) => {
                *RESTART.lock().unwrap_or_else(|e| e.into_inner()) = Some(run);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(Next::Close) => open = false,
            None => {}
        }
        // a running install keeps going with the window closed; it opens again when done
        if !open {
            self.window = false;
            if !self.busy() && !matches!(self.state, State::Installed { .. }) {
                self.state = State::Idle;
            }
        }
    }

    /// The version line and Check for updates button in About.
    pub fn about_ui(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let checking = self.busy();
            if ui.add_enabled(!checking, egui::Button::new("Check for updates")).clicked() {
                self.check(true, ui.ctx());
            }
            match &self.state {
                State::Checking { .. } => {
                    ui.spinner();
                    ui.weak("Checking…");
                }
                State::UpToDate => {
                    ui.colored_label(theme::SUCCESS, "You have the latest version");
                }
                State::Available(r) => {
                    if ui.link(format!("Gitout {} is available", r.version)).clicked() {
                        self.window = true;
                    }
                }
                State::Installing(r) => {
                    ui.spinner();
                    ui.weak(format!("Installing {}…", r.version));
                }
                State::Installed { version, .. } => {
                    if ui.link(format!("{version} is installed: restart to use it")).clicked() {
                        self.window = true;
                    }
                }
                State::Failed { error, .. } => {
                    ui.add(egui::Label::new(RichText::new(error).color(theme::ERROR)).wrap());
                }
                State::Idle => {}
            }
        });
    }
}

enum Next {
    Install(Release),
    Restart(PathBuf),
    Close,
}

/// Release notes for a label: Markdown headings and list marks made plain.
fn notes_text(md: &str) -> String {
    md.lines()
        .map(|l| {
            let t = l.trim_start();
            let plain = if let Some(h) = t.strip_prefix('#') {
                h.trim_start_matches('#').trim().to_string()
            } else if let Some(item) = t.strip_prefix("* ").or_else(|| t.strip_prefix("- ")) {
                format!("• {item}")
            } else {
                l.to_string()
            };
            plain.replace("**", "")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(u: &mut Updater, s: &Settings) {
        let start = std::time::Instant::now();
        while u.busy() {
            assert!(start.elapsed() < std::time::Duration::from_secs(20), "the updater never finished");
            u.poll(s);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn updater(api: String) -> Updater {
        Updater { api, ..Default::default() }
    }

    #[test]
    fn a_newer_release_is_offered_unless_it_was_skipped() {
        let json = serde_json::json!({"tag_name": "v999.0.0", "html_url": "https://x/page", "assets": []}).to_string();
        let base = crate::update::tests::serve(vec![("/latest".into(), json.into_bytes())]);
        let ctx = egui::Context::default();
        let mut s = Settings::default();

        let mut u = updater(format!("{base}/latest"));
        u.check(false, &ctx);
        settle(&mut u, &s);
        assert!(matches!(&u.state, State::Available(r) if r.version == "999.0.0"));
        assert!(u.window, "the startup check opens the window");

        s.skipped_version = "999.0.0".into();
        let mut u = updater(format!("{base}/latest"));
        u.check(false, &ctx);
        settle(&mut u, &s);
        assert_eq!(u.state, State::Idle);
        assert!(!u.window, "a skipped version is not offered on startup");

        u.check(true, &ctx);
        settle(&mut u, &s);
        assert!(matches!(u.state, State::Available(_)), "but it is from Check for updates");
    }

    #[test]
    fn being_up_to_date_or_offline_is_only_reported_when_asked() {
        let json = serde_json::json!({"tag_name": "v0.0.1", "assets": []}).to_string();
        let base = crate::update::tests::serve(vec![("/latest".into(), json.into_bytes())]);
        let ctx = egui::Context::default();
        let s = Settings::default();
        let mut u = updater(format!("{base}/latest"));
        u.check(false, &ctx);
        settle(&mut u, &s);
        assert_eq!(u.state, State::Idle);
        u.check(true, &ctx);
        settle(&mut u, &s);
        assert_eq!(u.state, State::UpToDate);

        let mut u = updater(format!("{base}/missing"));
        u.check(false, &ctx);
        settle(&mut u, &s);
        assert_eq!(u.state, State::Idle, "a failed startup check stays quiet");
        u.check(true, &ctx);
        settle(&mut u, &s);
        assert!(matches!(u.state, State::Failed { .. }));
    }

    #[test]
    fn update_and_restart_installs_over_the_target_and_offers_a_restart() {
        let suffix = update::asset_suffix().unwrap_or("-x86_64-linux.tar.gz");
        let name = format!("gitout-999.0.0{suffix}");
        let (archive, target, dir) = crate::update::tests::fake_install(&name);
        let sums = format!("{}  {name}\n", update::sha256_hex(&archive));
        let base = crate::update::tests::serve(vec![("/a".into(), archive), ("/sums".into(), sums.into_bytes())]);
        let release = Release {
            version: "999.0.0".into(),
            notes: String::new(),
            page: format!("{base}/page"),
            archive: Some(update::Asset { name: name.clone(), url: format!("{base}/a") }),
            sums: Some(update::Asset { name: "SHA256SUMS.txt".into(), url: format!("{base}/sums") }),
        };
        let ctx = egui::Context::default();
        let mut u = Updater { target: Some(target.clone()), ..Default::default() };
        u.install(release, &ctx);
        settle(&mut u, &Settings::default());
        let State::Installed { version, run } = &u.state else { panic!("{:?}", u.state) };
        assert_eq!(version, "999.0.0");
        let Target::Exe(exe) = &target else { unreachable!() };
        assert_eq!(run, exe);
        assert_eq!(std::fs::read_to_string(exe).unwrap(), "new");
        assert!(u.window);
        drop(dir);
    }

    #[test]
    fn the_window_draws_in_every_state() {
        let release = Release {
            version: "9.9.9".into(),
            notes: "## New\n- **Bold** item\n* other".into(),
            page: "https://x".into(),
            archive: None,
            sums: None,
        };
        assert_eq!(notes_text(&release.notes), "New\n• Bold item\n• other");
        let ctx = egui::Context::default();
        for state in [
            State::Available(release.clone()),
            State::Available(Release {
                archive: Some(update::Asset { name: "a".into(), url: "b".into() }),
                sums: Some(update::Asset { name: "a".into(), url: "b".into() }),
                ..release.clone()
            }),
            State::Installing(release.clone()),
            State::Installed { version: "9.9.9".into(), run: "/x".into() },
            State::Failed { error: "no network".into(), page: "https://x".into() },
            State::UpToDate,
            State::Checking { manual: true },
        ] {
            let mut u = Updater { state: state.clone(), window: true, ..Default::default() };
            let mut s = Settings::default();
            let mut out = ctx.run_ui(Default::default(), |ui| {
                u.window_ui(ui.ctx(), &mut s);
                u.about_ui(ui);
            });
            out.textures_delta.clear();
            assert_eq!(s, Settings::default(), "drawing changes no setting ({state:?})");
        }
    }
}
