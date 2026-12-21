#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod askpass;
mod change_groups;
mod dialogs;
mod editor;
mod file_tree;
mod highlight;
mod merge_state;
mod migrate;
mod settings;
mod standalone;
mod tab;
mod tab_order;
mod terminal;
mod theme;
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
    eframe::run_native("Gitout", options, Box::new(move |cc| Ok(Box::new(app::GitoutApp::new(cc, open, migrated)))))
}
