#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod askpass;
mod dialogs;
mod editor;
mod file_tree;
mod highlight;
mod merge_state;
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
    if let Some(code) = oxigit_core::helper::run_helper(&args) {
        std::process::exit(code);
    }
    if let Some(code) = askpass::run_if_requested(&args) {
        std::process::exit(code);
    }
    // `git difftool` / `git mergetool` with Oxigit registered as the tool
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
            .with_title("Oxigit")
            .with_app_id("oxigit")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([800.0, 500.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("bundled icon is a valid PNG"),
            ),
        ..Default::default()
    };
    eframe::run_native("Oxigit", options, Box::new(move |cc| Ok(Box::new(app::OxigitApp::new(cc, open)))))
}
