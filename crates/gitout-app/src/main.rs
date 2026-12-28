#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod askpass;
mod change_groups;
mod close_worktree;
mod dialogs;
mod editor;
mod file_tree;
mod highlight;
mod logging;
mod merge_state;
mod migrate;
#[cfg(test)]
mod screenshots;
mod settings;
mod settings_ui;
mod standalone;
mod tab;
mod tab_order;
mod terminal;
mod theme;
mod update;
mod updater;
mod util;
mod views;
mod watcher;
mod worker;

use std::path::PathBuf;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    // Helper modes invoked by git itself.
    if let Some(code) = gitout_core::helper::run_helper(&args) {
        std::process::exit(code);
    }
    if let Some(code) = askpass::run_if_requested(&args) {
        std::process::exit(code);
    }
    // `git difftool` / `git mergetool` with Gitout registered as the tool
    match standalone::parse(&args) {
        Some(Ok(tool)) => std::process::exit(standalone::run(tool)),
        Some(Err(usage)) => {
            eprintln!("{usage}");
            std::process::exit(2);
        }
        None => {}
    }
    // Prints the version and exits without a window; the release workflow runs this on Windows to check that
    // the cross-built exe starts at all (0.18.0 crashed before main).
    if wants_version(&args) {
        println!("Gitout {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    // after the helper modes: git runs those, often, and they handle passwords
    match logging::dir().and_then(|d| logging::init(&d)) {
        Some(path) => log::info!(
            "Gitout {} started on {} {} (log: {})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            path.display()
        ),
        None => eprintln!("gitout: cannot open the log file; running without one"),
    }
    let open: Vec<PathBuf> = args.iter().skip(1).filter(|a| !a.starts_with('-')).map(PathBuf::from).collect();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Gitout")
            .with_app_id("gitout")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([800.0, 500.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("bundled icon is a valid PNG"),
            ),
        ..Default::default()
    };
    // Gitout was called Oxigit: its settings come along the first time
    let migrated = migrate::copy_old_settings("Gitout");
    let result = eframe::run_native(
        "Gitout",
        options,
        Box::new(move |cc| Ok(Box::new(app::GitoutApp::new(cc, open, migrated)))),
    );
    // Restart now, after an update: start the new copy once this one has saved and closed
    if let Some(run) = updater::RESTART.lock().ok().and_then(|mut r| r.take()) {
        log::info!("Starting the updated Gitout at {}", run.display());
        if let Err(e) = update::launch(&run) {
            log::error!("Cannot start {}: {e}", run.display());
        }
    }
    match &result {
        Ok(()) => log::info!("Gitout closed"),
        Err(e) => log::error!("Gitout stopped: {e}"),
    }
    result
}

/// `gitout --version` (or `-V`) as the only argument.
fn wants_version(args: &[String]) -> bool {
    args.len() == 2 && matches!(args[1].as_str(), "--version" | "-V")
}

#[cfg(test)]
mod main_tests {
    use super::wants_version;

    fn args(a: &[&str]) -> Vec<String> {
        std::iter::once("gitout").chain(a.iter().copied()).map(String::from).collect()
    }

    #[test]
    fn version_flag_alone_prints_the_version_and_nothing_else_does() {
        assert!(wants_version(&args(&["--version"])));
        assert!(wants_version(&args(&["-V"])));
        assert!(!wants_version(&args(&[])));
        assert!(!wants_version(&args(&["/some/repo"])));
        // a repository path after it still opens the app, as before
        assert!(!wants_version(&args(&["--version", "/some/repo"])));
    }
}
