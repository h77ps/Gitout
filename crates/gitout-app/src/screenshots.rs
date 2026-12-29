//! The README's screenshots, rendered without a window by egui_kittest (wgpu; a software Vulkan driver
//! such as Mesa's lavapipe is enough). Of the made-up repositories `scripts/screenshots/demo.sh` builds.
//!
//! `scripts/screenshots/take.sh` runs this: it is an ignored test, since it needs those repositories and
//! a GPU adapter. `GITOUT_DEMO` is the demo folder, `GITOUT_SHOTS` where the PNGs go.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;

use crate::app::GitoutApp;
use crate::tab::{Action, View};

const SIZE: egui::Vec2 = egui::vec2(1440.0, 880.0);
const SCALE: f32 = 1.5;

fn harness(repo: &Path, dark: bool) -> Harness<'static, GitoutApp> {
    let repo = repo.to_path_buf();
    let mut h = Harness::builder()
        .with_size(SIZE)
        .with_pixels_per_point(SCALE)
        .build_eframe(move |cc| GitoutApp::new(cc, vec![repo], false));
    h.state_mut().settings.dark = dark;
    wait(&mut h, "the repository to load", |a| a.tabs.first().is_some_and(|t| t.snapshot.is_some() && t.log.is_some()));
    h
}

/// Steps the app until `done`, letting its workers answer.
fn wait(h: &mut Harness<'static, GitoutApp>, what: &str, done: impl Fn(&GitoutApp) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(30));
    }
    // a few more frames, so layout settles and animations end
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn apply(h: &mut Harness<'static, GitoutApp>, actions: Vec<Action>) {
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    let settings = app.settings.clone();
    app.tabs[0].apply(actions, &ctx, &settings);
}

fn save(h: &mut Harness<'static, GitoutApp>, out: &Path, name: &str) {
    let mut image = h.render().expect("rendering failed (is a Vulkan driver such as lavapipe installed?)");
    // the window's clear colour, which the app paints under its unframed panels (see `clear_color`)
    let bg = h.ctx.global_style().visuals.panel_fill;
    for p in image.pixels_mut() {
        let a = p[3] as f32 / 255.0;
        for (c, b) in p.0.iter_mut().take(3).zip([bg.r(), bg.g(), bg.b()]) {
            *c = (*c as f32 * a + b as f32 * (1.0 - a)).round() as u8;
        }
        p[3] = 255;
    }
    let path = out.join(format!("{name}.png"));
    image.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

fn commit_id(app: &GitoutApp, summary: &str) -> String {
    let log = app.tabs[0].log.as_ref().unwrap();
    log.commits.iter().find(|c| c.summary == summary).unwrap_or_else(|| panic!("no commit {summary}")).id.clone()
}

#[test]
#[ignore = "run by scripts/screenshots/take.sh"]
fn readme_screenshots() {
    let demo = PathBuf::from(std::env::var("GITOUT_DEMO").expect("GITOUT_DEMO: the folder demo.sh built"));
    let out = PathBuf::from(std::env::var("GITOUT_SHOTS").expect("GITOUT_SHOTS: where to write the PNGs"));
    std::fs::create_dir_all(&out).unwrap();
    let repo = demo.join("tidepool");

    // History: every branch, a merge selected, with the file list and a diff
    let mut h = harness(&repo, true);
    {
        let app = h.state_mut();
        app.settings.history_head_only = false;
        app.broadcast_options();
        app.tabs[0].view = View::History;
    }
    wait(&mut h, "every branch's history", |a| {
        a.tabs[0].log.as_ref().is_some_and(|l| l.commits.iter().any(|c| c.summary == "Name the moon's phase"))
    });
    let id = commit_id(h.state(), "Add the K1 constituent");
    apply(&mut h, vec![Action::SelectCommit(id.clone())]);
    wait(&mut h, "the commit's details", |a| a.tabs[0].commit_detail.as_ref().is_some_and(|d| d.info.id == id));
    if let Some(d) = &mut h.state_mut().tabs[0].commit_detail {
        d.selected_file = d.files.iter().position(|f| f.diff.path == "src/harmonics.rs").unwrap_or(0);
    }
    wait(&mut h, "the diff", |_| true);
    save(&mut h, &out, "history");

    // Changes: work in progress, a partly staged file, the diff with changed characters marked
    {
        let app = h.state_mut();
        app.settings.history_head_only = true;
        app.broadcast_options();
        app.tabs[0].view = View::Changes;
        app.tabs[0].commit_msg = "Pick a station with ?station=".into();
    }
    apply(&mut h, vec![Action::SelectChange { path: "src/tides.rs".into(), staged: true }]);
    wait(&mut h, "the staged diff", |a| a.tabs[0].working_diff.as_ref().is_some_and(|d| d.diff.path == "src/tides.rs"));
    save(&mut h, &out, "changes");

    // Side by side
    h.state_mut().settings.diff_side_by_side = true;
    apply(&mut h, vec![Action::SelectChange { path: "web/app.js".into(), staged: false }]);
    wait(&mut h, "the side-by-side diff", |a| {
        a.tabs[0].working_diff.as_ref().is_some_and(|d| d.diff.path == "web/app.js")
    });
    save(&mut h, &out, "side-by-side");

    // Light theme: HEAD's history with its upstream (two commits to pull)
    {
        let app = h.state_mut();
        app.settings.dark = false;
        app.settings.diff_side_by_side = false;
        // syntax colours are worked out by the workers, for the theme
        app.broadcast_options();
        app.tabs[0].view = View::History;
    }
    wait(&mut h, "HEAD's history", |a| {
        a.tabs[0].log.as_ref().is_some_and(|l| !l.commits.iter().any(|c| c.summary == "Name the moon's phase"))
    });
    let id = commit_id(h.state(), "Listen on port 8081");
    apply(&mut h, vec![Action::SelectCommit(id.clone())]);
    wait(&mut h, "the commit's details", |a| a.tabs[0].commit_detail.as_ref().is_some_and(|d| d.info.id == id));
    save(&mut h, &out, "light");
    drop(h);

    // The three-way merge tool on a conflict
    let mut h = harness(&demo.join("tidepool-merge"), true);
    apply(&mut h, vec![Action::MergeTool("src/tides.rs".into())]);
    wait(&mut h, "the merge tool", |a| {
        a.tabs[0].view == View::Merge && a.tabs[0].merge_tool.as_ref().is_some_and(|m| m.tool.is_some())
    });
    save(&mut h, &out, "merge");
}

#[test]
#[ignore = "a close-up of the tab strip, for checking its spacing"]
fn tab_strip_shot() {
    let demo = PathBuf::from(std::env::var("GITOUT_DEMO").expect("GITOUT_DEMO"));
    let out = PathBuf::from(std::env::var("GITOUT_SHOTS").expect("GITOUT_SHOTS"));
    std::fs::create_dir_all(&out).unwrap();
    let repos = vec![demo.join("tidepool"), demo.join("tidepool-merge")];
    let mut h = Harness::builder()
        .with_size(egui::vec2(700.0, 120.0))
        .with_pixels_per_point(2.0)
        .build_eframe(move |cc| GitoutApp::new(cc, repos, false));
    wait(&mut h, "the repositories to load", |a| a.tabs.len() == 2 && a.tabs.iter().all(|t| t.snapshot.is_some()));
    save(&mut h, &out, "tabs");
}
