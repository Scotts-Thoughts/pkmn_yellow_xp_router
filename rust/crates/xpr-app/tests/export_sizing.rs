//! Graphic exports are sized for a 1920x1080 video canvas, not the window:
//! the battle summary is laid out wide enough that no two texts overlap,
//! and the scale grows small graphics without filling the frame.

use std::path::PathBuf;
use std::sync::Arc;

use egui::epaint::Shape;
use egui::{Rect, Vec2};
use xpr_app::assets::Assets;
use xpr_app::battle_ui::{BattleUiActions, ScreenshotMode};
use xpr_app::controller::MainController;
use xpr_app::event_details::{DetailsActions, EventDetails};
use xpr_app::screenshot::{self, battle_layout_width, export_scale, Offscreen, ShotKind, BATTLE_COL_W, VIDEO_CANVAS, VIDEO_MARGIN};
use xpr_core::{Config, Paths};
use xpr_data::Registry;
use xpr_ui_kit::theme::Theme;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

#[test]
fn scale_grows_small_graphics_less_than_big_ones() {
    let avail = VIDEO_CANVAS - 2.0 * VIDEO_MARGIN;
    // nothing scaled up more than 2x
    assert!(export_scale(Vec2::new(10.0, 10.0), 1.0) <= 2.0);
    // a graphic near the canvas size nearly fills it, and never overflows
    let big = Vec2::new(avail.x * 0.4, avail.y * 0.9);
    let s = export_scale(big, 1.0);
    assert!(big.y * s <= avail.y + 0.01 && big.y * s > avail.y * 0.98, "{}", big.y * s);
    // a small one is enlarged, but stays well short of filling the canvas
    let small = Vec2::new(avail.x * 0.3, avail.y * 0.1);
    let s = export_scale(small, 1.0);
    assert!(s > 1.5 && small.x * s < avail.x * 0.6, "{s}");
    // bigger in, bigger out
    let mut last = 0.0;
    for i in 1..=12 {
        let size = Vec2::new(avail.x * i as f32 / 10.0, 10.0);
        let out = size.x * export_scale(size, 0.1);
        assert!(out >= last - 0.01, "output width shrank at {i}");
        last = out;
    }
    // too big: scaled down to fit, but no further than the minimum
    assert!((export_scale(Vec2::new(avail.x * 2.0, 10.0), 0.1) - 0.5).abs() < 1e-4);
    assert_eq!(export_scale(Vec2::new(avail.x * 4.0, 10.0), 1.0), 1.0);
}

/// Every text drawn in the last pass, as its screen rect.
fn text_rects(off: &Offscreen) -> Vec<(Rect, String)> {
    fn walk(shape: &Shape, out: &mut Vec<(Rect, String)>) {
        match shape {
            Shape::Text(t) if !t.galley.job.text.trim().is_empty() => out.push((t.galley.rect.translate(t.pos.to_vec2()), t.galley.job.text.clone())),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in off.last_shapes() {
        walk(&cs.shape, &mut out);
    }
    out
}

fn overlaps(texts: &[(Rect, String)]) -> Vec<String> {
    let mut bad = Vec::new();
    for (i, (a, ta)) in texts.iter().enumerate() {
        for (b, tb) in &texts[i + 1..] {
            let r = a.intersect(*b);
            if r.width() > 0.5 && r.height() > 2.0 {
                bad.push(format!("{ta:?} / {tb:?}"));
            }
        }
    }
    bad
}

#[test]
fn battle_exports_leave_no_text_overlapping() {
    let root = repo_root();
    let mut cfg = Config::load(&xpr_app::scratch_config_path());
    let theme = Theme::from_config(&cfg);
    let mut checked = 0;
    let mut narrow_collisions = 0;
    for route in ["f-ditto-tests.json", "platinum_chimchar.json", "yellow-pinsir-lv10brock.json"] {
        let registry = Arc::new(Registry::new(root.join("raw_pkmn_data"), PathBuf::new()));
        let mut ctrl = MainController::new(registry, Paths::new(root.clone()));
        ctrl.load_route(&root.join("tests/test_data").join(route));
        let _ = ctrl.take_signals();
        let gen = ctrl.gen().unwrap();
        let fights: Vec<_> = ctrl
            .router
            .all_groups()
            .into_iter()
            .filter(|g| ctrl.router.group(*g).unwrap().event_definition.trainer_def.is_some() && ctrl.router.group(*g).unwrap().event_definition.pokemon_list(&gen).is_ok())
            .collect();
        let mut details = EventDetails::new(&cfg);
        for fight in fights.into_iter().rev().take(6) {
            ctrl.select_new_events(vec![fight]);
            let _ = ctrl.take_signals();
            details.handle_selection(&cfg, &mut ctrl, &mut DetailsActions::default());
            let sig = ctrl.take_signals();
            if sig.route_changed {
                details.handle_route_change(&cfg, &mut ctrl);
            }
            details.drain_battle_signals(&cfg, &mut ctrl);
            details.battle_ui.screenshot_mode = Some(ScreenshotMode::Full);
            let draw = |col_w: f32, details: &mut EventDetails, cfg: &mut Config, ctrl: &mut MainController| -> (Vec<(Rect, String)>, f32) {
                let mut off = Offscreen::new(&theme, 1.0, 8192);
                let mut assets = Assets::new();
                off.render(Vec2::new(battle_layout_width(col_w), 4_000.0), 2, |ui| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                        let mut actions = BattleUiActions::default();
                        details.battle_ui.ui(ui, &theme, cfg, &mut details.bc, ctrl, &mut assets, &mut actions);
                    });
                });
                (text_rects(&off), details.battle_ui.geometry.needed_col_w)
            };
            // a narrow window's layout collides (the detector works) ...
            let (texts, needed) = draw(70.0, &mut details, &mut cfg, &mut ctrl);
            if !overlaps(&texts).is_empty() {
                narrow_collisions += 1;
            }
            // ... the export's layout never does
            let col_w = BATTLE_COL_W.max(needed.ceil());
            let (texts, _) = draw(col_w, &mut details, &mut cfg, &mut ctrl);
            let bad = overlaps(&texts);
            assert!(bad.is_empty(), "{route}: overlapping texts at column width {col_w}: {bad:?}");
            details.battle_ui.screenshot_mode = None;
            // the export itself comes out (single matchups too)
            let canvas = screenshot::render_battle_export(&mut details.battle_ui, &mut details.bc, &theme, &mut cfg, &mut ctrl, &ShotKind::BattleSummary, 8192).unwrap();
            assert!(canvas.width as f32 <= VIDEO_CANVAS.x && canvas.height as f32 <= VIDEO_CANVAS.y, "{}x{}", canvas.width, canvas.height);
            checked += 1;
        }
    }
    assert!(checked >= 10, "checked {checked} fights");
    assert!(narrow_collisions > 0, "a 70-point column should make texts collide");
}
