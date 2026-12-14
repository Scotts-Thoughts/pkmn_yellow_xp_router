//! Render the app's graphic exports headless, through the same code the
//! export menu runs (`screenshot::render_*_export`), for reviewing their
//! sizing against a 1920x1080 video canvas. For every test route: the
//! battle summary, player and enemy ranges, and one matchup (full / player /
//! enemy) of trainer fights with 1 to 6 mons, plus the event list, run
//! summary and setup summary. Each PNG is also written placed on a
//! 1920x1080 frame (`*_on_1080p.png`, checkerboard behind) so its size in
//! the video is visible at a glance.
//!
//! ```text
//! cargo run -p xpr-app --example export_samples -- [out_dir] [route.json ...]
//! ```
//!
//! `out_dir` defaults to `scratch/export_samples` in the repo, which git
//! ignores: sample graphics are for review and are never committed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::Vec2;
use xpr_app::battle_ui::ScreenshotMode;
use xpr_app::controller::MainController;
use xpr_app::event_details::{DetailsActions, EventDetails};
use xpr_app::route_list::RouteList;
use xpr_app::screenshot::{self, Canvas, ShotKind, VIDEO_CANVAS};
use xpr_app::summaries::{setup_summary_text, RunSummary};
use xpr_core::{Config, Paths};
use xpr_data::Registry;
use xpr_engine::NodeId;
use xpr_ui_kit::theme::Theme;

const MAX_TEX: usize = 8192;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// The PNG, and a copy centered on a 1920x1080 checkerboard frame.
fn save(canvas: &Canvas, dir: &Path, name: &str, report: &mut Vec<String>) {
    let path = dir.join(format!("{name}.png"));
    canvas.save(&path).unwrap();
    let img = canvas.to_image();
    let (fw, fh) = (VIDEO_CANVAS.x as u32, VIDEO_CANVAS.y as u32);
    let mut frame = image::RgbaImage::from_fn(fw, fh, |x, y| {
        let c = if ((x / 40) + (y / 40)) % 2 == 0 { 0x2a } else { 0x33 };
        image::Rgba([c, c, c, 255])
    });
    let ox = (fw as i64 - img.width() as i64) / 2;
    let oy = (fh as i64 - img.height() as i64) / 2;
    image::imageops::overlay(&mut frame, &img, ox, oy);
    frame.save(dir.join(format!("{name}_on_1080p.png"))).unwrap();
    let line = format!("{name}: {}x{}{}", img.width(), img.height(), if img.width() > fw || img.height() > fh { "  (larger than the frame)" } else { "" });
    println!("{line}");
    report.push(line);
}

fn frame(cfg: &Config, ctrl: &mut MainController, details: &mut EventDetails) {
    let sig = ctrl.take_signals();
    if sig.route_changed {
        details.handle_route_change(cfg, ctrl);
    }
    details.drain_battle_signals(cfg, ctrl);
}

/// One trainer fight per enemy-team size (1..=6), the last of each in the route.
fn fights_by_size(ctrl: &MainController) -> Vec<(usize, NodeId, String)> {
    let gen = ctrl.gen().unwrap();
    let mut out: Vec<(usize, NodeId, String)> = Vec::new();
    for g in ctrl.router.all_groups() {
        let def = &ctrl.router.group(g).unwrap().event_definition;
        let Some(t) = def.trainer_def.as_ref() else { continue };
        let Ok(n) = def.pokemon_list(&gen).map(|l| l.len()) else { continue };
        if !(1..=6).contains(&n) {
            continue;
        }
        let name = t.trainer_name.clone();
        if let Some(slot) = out.iter_mut().find(|(c, _, _)| *c == n) {
            *slot = (n, g, name);
        } else {
            out.push((n, g, name));
        }
    }
    out.sort_by_key(|(n, _, _)| *n);
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = repo_root();
    let out_dir = args.first().map(PathBuf::from).unwrap_or_else(|| root.join("scratch/export_samples"));
    std::fs::create_dir_all(&out_dir).unwrap();
    let routes: Vec<PathBuf> = if args.len() > 1 {
        args[1..].iter().map(PathBuf::from).collect()
    } else {
        ["yellow-pinsir-lv10brock.json", "c-porygon-1-.json", "f-ditto-tests.json", "platinum_chimchar.json"].iter().map(|r| root.join("tests/test_data").join(r)).collect()
    };
    let mut cfg = Config::load(&xpr_app::scratch_config_path());
    let theme = Theme::from_config(&cfg);
    let mut report = Vec::new();
    for route in routes {
        let stem = route.file_stem().unwrap().to_string_lossy().to_string();
        let dir = out_dir.join(&stem);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = Paths::new(root.clone());
        let registry = Arc::new(Registry::new(root.join("raw_pkmn_data"), PathBuf::new()));
        let mut ctrl = MainController::new(registry, paths);
        ctrl.load_route(&route);
        let _ = ctrl.take_signals();
        if ctrl.gen().is_none() {
            eprintln!("{stem}: route did not load");
            continue;
        }
        report.push(format!("== {stem}"));

        let mut details = EventDetails::new(&cfg);
        for (n, fight, trainer) in fights_by_size(&ctrl) {
            ctrl.select_new_events(vec![fight]);
            let _ = ctrl.take_signals();
            details.handle_selection(&cfg, &mut ctrl, &mut DetailsActions::default());
            frame(&cfg, &mut ctrl, &mut details);
            let tag = format!("{n}mon_{}", trainer.replace([' ', '.', '/', '\''], "_"));
            let first = (0..6).find(|i| details.bc.get_pkmn_info(*i, true).is_some() || details.bc.get_pkmn_info(*i, false).is_some());
            let mut kinds: Vec<(ShotKind, String)> = Vec::new();
            if n > 1 {
                kinds.push((ShotKind::BattleSummary, "battle_summary".into()));
                kinds.push((ShotKind::PlayerRanges, "player_ranges".into()));
                kinds.push((ShotKind::EnemyRanges, "enemy_ranges".into()));
            }
            if let Some(idx) = first {
                kinds.push((ShotKind::Matchup { idx, mode: ScreenshotMode::Full }, "matchup".into()));
                kinds.push((ShotKind::Matchup { idx, mode: ScreenshotMode::Player }, "matchup_player".into()));
                kinds.push((ShotKind::Matchup { idx, mode: ScreenshotMode::Enemy }, "matchup_enemy".into()));
            }
            for (kind, label) in kinds {
                match screenshot::render_battle_export(&mut details.battle_ui, &mut details.bc, &theme, &mut cfg, &mut ctrl, &kind, MAX_TEX) {
                    Ok(c) => save(&c, &dir, &format!("{tag}_{label}"), &mut report),
                    Err(e) => eprintln!("{stem} {tag} {label}: {e}"),
                }
            }
        }

        // event list: a narrow window's list (700 x 900 points)
        let mut list = RouteList::new(&cfg);
        match screenshot::render_event_list_export(&mut list, &theme, &cfg, &mut ctrl, Vec2::new(700.0, 900.0), MAX_TEX) {
            Ok(c) => save(&c, &dir, "event_list", &mut report),
            Err(e) => eprintln!("{stem} event_list: {e}"),
        }
        let mut rs = RunSummary::new(false);
        rs.refresh(&ctrl);
        match screenshot::render_run_summary_export(&rs, &theme, MAX_TEX) {
            Ok(c) => save(&c, &dir, "run_summary", &mut report),
            Err(e) => eprintln!("{stem} run_summary: {e}"),
        }
        match screenshot::render_setup_summary_export(&setup_summary_text(&ctrl), &theme, MAX_TEX) {
            Ok(c) => save(&c, &dir, "setup_summary", &mut report),
            Err(e) => eprintln!("{stem} setup_summary: {e}"),
        }
    }
    std::fs::write(out_dir.join("sizes.txt"), report.join("\n")).unwrap();
}
