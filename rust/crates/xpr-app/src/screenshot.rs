//! Screenshot export (`_grab_transparent` / `widget.render(pixmap)` in the Qt
//! app): the widget is drawn into a private egui context on a transparent
//! canvas of any size, tessellated, and rasterised here in software. The PNG
//! therefore holds only the widget — no window background between the cards,
//! no menus, tooltips or hover states, and no scroll viewport cutting the
//! content off — with the same anti-aliased rounded corners the cards have
//! on screen. The framebuffer capture (`ViewportCommand::Screenshot`) is
//! only kept for the unattended smoke run.

use std::path::Path;
use std::sync::Arc;

use egui::{ColorImage, Rect, Vec2};

use crate::battle_ui::ScreenshotMode;

#[derive(Clone, Debug, PartialEq)]
pub enum ShotKind {
    EventList,
    BattleSummary,
    PlayerRanges,
    EnemyRanges,
    Matchup { idx: usize, mode: ScreenshotMode },
    RunSummary,
    SetupSummary,
    /// The active tab of the route-compare page.
    Compare,
    /// The world map (`map/export.rs`'s synchronous path), current view at
    /// 1× with the current toggles: `XPR_SMOKE_EXPORT=map`.
    Map,
}

impl ShotKind {
    /// `take_screenshot`'s image name (the part after the route name).
    pub fn image_name(&self) -> String {
        match self {
            ShotKind::EventList => "event_list".to_string(),
            ShotKind::BattleSummary => "battle_summary".to_string(),
            ShotKind::PlayerRanges => "player_ranges".to_string(),
            ShotKind::EnemyRanges => "enemy_ranges".to_string(),
            ShotKind::Matchup { idx, mode } => match mode {
                ScreenshotMode::Full => format!("matchup_{}", idx + 1),
                ScreenshotMode::Player => format!("matchup_{}_player_ranges", idx + 1),
                ScreenshotMode::Enemy => format!("matchup_{}_enemy_ranges", idx + 1),
            },
            ShotKind::RunSummary => "run_summary".to_string(),
            ShotKind::SetupSummary => "setup_summary".to_string(),
            ShotKind::Compare => "compare".to_string(),
            ShotKind::Map => "map".to_string(),
        }
    }

    /// The battle summary layout the kind is drawn with, if it is one.
    pub fn battle_mode(&self) -> Option<ScreenshotMode> {
        match self {
            ShotKind::BattleSummary => Some(ScreenshotMode::Full),
            ShotKind::PlayerRanges => Some(ScreenshotMode::Player),
            ShotKind::EnemyRanges => Some(ScreenshotMode::Enemy),
            ShotKind::Matchup { mode, .. } => Some(*mode),
            _ => None,
        }
    }
}

/// The corner radius of the matchup cards (`border-radius: 6px`), which the
/// cut edge of a half export gets too.
pub const CARD_RADIUS: f32 = 6.0;

// The offscreen context and its software rasteriser live in xpr-ui-kit so
// other crates can render PNGs headless too.
pub use xpr_ui_kit::offscreen::{rect_to_pixels, Canvas, Offscreen};

// ---------------------------------------------------------------------------
// Export sizing
// ---------------------------------------------------------------------------
//
// Exports are made to be placed on a 1920x1080 video canvas, so neither the
// window's size nor the monitor's scaling decides how big they come out:
//
// * Width: each graphic is laid out at a fixed standard width, widened when
//   its text needs more room, so numbers and labels never run into each
//   other however narrow the window is.
// * Scale: the graphic's size at 1 px per point, against the canvas minus a
//   margin, gives its fill `f0` (the larger of its width and height
//   fractions). Big graphics (a six-matchup battle summary) are scaled to
//   nearly fill the canvas; small ones (one matchup, one side's ranges) are
//   scaled up too, but by less, so they are not tiny in the middle of the
//   frame without being blown up to fill it. The scale is `2 - f0`: the
//   output fills `f0 * (2 - f0)` of the canvas, so a graphic at 30 % of the
//   canvas ends at 51 %, one at 60 % at 84 %, one at 80 % at 96 %, and
//   nothing is ever scaled up more than 2x. A graphic bigger than the canvas
//   is scaled down to fit, no further than its kind's minimum scale.

/// The video frame the exports are sized for (pixels).
pub const VIDEO_CANVAS: Vec2 = Vec2::new(1920.0, 1080.0);
/// Space kept free on each side of the canvas (pixels): left/right, top/bottom.
pub const VIDEO_MARGIN: Vec2 = Vec2::new(60.0, 40.0);

/// Pixels per point for a graphic of `size` points (see above). `min_scale`
/// bounds the shrinking of a graphic too big for the canvas: long lists
/// (event diffs) stay readable at 1x and are meant to be panned in a video.
pub fn export_scale(size: Vec2, min_scale: f32) -> f32 {
    let avail = VIDEO_CANVAS - 2.0 * VIDEO_MARGIN;
    if size.x <= 0.0 || size.y <= 0.0 {
        return 1.0;
    }
    let f0 = (size.x / avail.x).max(size.y / avail.y);
    if f0 >= 1.0 {
        return (1.0 / f0).max(min_scale);
    }
    2.0 - f0
}

/// The move-column width (points) battle exports are laid out at when their
/// text fits: the eight columns plus the divider make a 1242-point summary.
pub const BATTLE_COL_W: f32 = 152.0;
/// The battle summary's canvas width (points) for move columns `col_w` wide:
/// eight columns, the 12-point divider, the card's 2-point margins and the
/// summary's own (see `BattleSummaryUi::ui` / `mon_pair`).
pub fn battle_layout_width(col_w: f32) -> f32 {
    8.0 * col_w + 14.0 + 4.0 + 4.0
}

/// Room beside the event list's columns in its export (points): the list's
/// border and its vertical scroll bar.
pub const EVENT_LIST_SIDE_W: f32 = 16.0;
/// The route compare page's export width (points).
pub const COMPARE_EXPORT_W: f32 = 1280.0;
/// The setup summary's widest export (points); shorter text gets a box
/// just wide enough for it.
pub const SETUP_SUMMARY_W: f32 = 520.0;

/// Render `draw` on a `canvas` of points twice: once at 1 px per point to
/// measure the crop it returns, then at [`export_scale`] of that size, and
/// rasterise the crop of the second pass. Returns the canvas and its scale.
/// Each context gets its own [`Assets`](crate::assets::Assets): a texture
/// loaded into one context is a blank square in the other.
pub fn render_for_video(
    theme: &xpr_ui_kit::theme::Theme,
    max_texture_side: usize,
    canvas: Vec2,
    passes: usize,
    min_scale: f32,
    mut draw: impl FnMut(&mut egui::Ui, &mut crate::assets::Assets) -> Rect,
) -> Result<(Canvas, f32, Rect), String> {
    let mut crop = Rect::NOTHING;
    let mut measure = Offscreen::new(theme, 1.0, max_texture_side);
    let mut assets = crate::assets::Assets::new();
    measure.render(canvas, passes, |root| crop = draw(root, &mut assets));
    if !crop.is_positive() {
        return Err("nothing to export".to_string());
    }
    let scale = export_scale(crop.size(), min_scale);
    let mut off = Offscreen::new(theme, scale, max_texture_side);
    let mut assets = crate::assets::Assets::new();
    let prims = off.render(canvas, passes, |root| crop = draw(root, &mut assets));
    if !crop.is_positive() {
        return Err("nothing to export".to_string());
    }
    Ok((off.rasterize(&prims, crop)?, scale, crop))
}

/// The battle summary export (`ShotKind::BattleSummary`, the player / enemy
/// halves and single matchups): the cards laid out at [`BATTLE_COL_W`], or
/// wider when a column's text needs it, scaled for the video canvas, with
/// the card corners the crop cuts through rounded.
#[allow(clippy::too_many_arguments)]
pub fn render_battle_export(
    battle_ui: &mut crate::battle_ui::BattleSummaryUi,
    bc: &mut crate::battle::BattleController,
    theme: &xpr_ui_kit::theme::Theme,
    cfg: &mut xpr_core::Config,
    ctrl: &mut crate::controller::MainController,
    kind: &ShotKind,
    max_texture_side: usize,
) -> Result<Canvas, String> {
    use crate::assets::Assets;
    use crate::battle_ui::BattleUiActions;
    let mode = kind.battle_mode().ok_or("not a battle summary export")?;
    let visible: Vec<usize> = (0..6).filter(|i| bc.get_pkmn_info(*i, true).is_some() || bc.get_pkmn_info(*i, false).is_some()).collect();
    let matchup_pos = match kind {
        ShotKind::Matchup { idx, .. } => Some(visible.iter().position(|i| i == idx).ok_or("matchup is not shown")?),
        _ => None,
    };
    battle_ui.screenshot_mode = Some(mode);
    let draw_at = |root: &mut egui::Ui, assets: &mut Assets, col_w: f32, battle_ui: &mut crate::battle_ui::BattleSummaryUi, bc: &mut crate::battle::BattleController, cfg: &mut xpr_core::Config, ctrl: &mut crate::controller::MainController| -> Rect {
        let width = battle_layout_width(col_w);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| {
            ui.set_max_width(width);
            let mut actions = BattleUiActions::default();
            battle_ui.ui(ui, theme, cfg, bc, ctrl, assets, &mut actions);
        });
        battle_crop(&battle_ui.geometry, mode, matchup_pos).unwrap_or(Rect::NOTHING)
    };
    // the column width: the standard one, or what the text needs
    let result = (|| -> Result<Canvas, String> {
        let mut measure = Offscreen::new(theme, 1.0, max_texture_side);
        let tall = Vec2::new(battle_layout_width(BATTLE_COL_W), 16_000.0);
        let mut assets = Assets::new();
        measure.render(tall, 2, |root| {
            draw_at(root, &mut assets, BATTLE_COL_W, battle_ui, bc, cfg, ctrl);
        });
        let col_w = BATTLE_COL_W.max(battle_ui.geometry.needed_col_w.ceil());
        let canvas = Vec2::new(battle_layout_width(col_w), 16_000.0);
        let (mut canvas, scale, crop) = render_for_video(theme, max_texture_side, canvas, 2, 0.6, |root, assets| draw_at(root, assets, col_w, battle_ui, bc, cfg, ctrl))?;
        // `_round_container_corners` on every card the crop cuts through
        let containers: Vec<[i64; 4]> = battle_ui.geometry.mon_pair_rects.iter().map(|m| m.intersect(crop)).filter(|m| m.is_positive()).map(|m| rect_to_pixels(m, scale, crop)).collect();
        canvas.round_corners(&containers, CARD_RADIUS * scale);
        Ok(canvas)
    })();
    battle_ui.screenshot_mode = None;
    result
}

/// The event list export: the list body at the window's height and scroll
/// position (`size`, points), exactly as wide as its columns whatever the
/// window's width (no column cut off, no empty space after them), scaled
/// for the video canvas.
pub fn render_event_list_export(
    route_list: &mut crate::route_list::RouteList,
    theme: &xpr_ui_kit::theme::Theme,
    cfg: &xpr_core::Config,
    ctrl: &mut crate::controller::MainController,
    size: Vec2,
    max_texture_side: usize,
) -> Result<Canvas, String> {
    let mut measure = Offscreen::new(theme, 1.0, max_texture_side);
    measure.render(size, 2, |root| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| {
            route_list.export_ui(ui, theme, cfg, ctrl);
        });
    });
    let size = Vec2::new(route_list.columns_width + EVENT_LIST_SIDE_W, size.y);
    let (canvas, _, _) = render_for_video(theme, max_texture_side, size, 3, 0.75, |root, _| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
            route_list.export_ui(ui, theme, cfg, ctrl);
        });
        Rect::from_min_size(egui::Pos2::ZERO, size)
    })?;
    Ok(canvas)
}

/// The run summary export: the gradient grid alone (no toolbar) at its
/// natural size, scaled for the video canvas.
pub fn render_run_summary_export(rs: &crate::summaries::RunSummary, theme: &xpr_ui_kit::theme::Theme, max_texture_side: usize) -> Result<Canvas, String> {
    let (canvas, _, _) = render_for_video(theme, max_texture_side, Vec2::new(8_000.0, 8_000.0), 2, 0.6, |root, _| {
        let mut grid_rect = Rect::NOTHING;
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| {
            grid_rect = rs.grid(ui, theme);
        });
        grid_rect
    })?;
    Ok(canvas)
}

/// The setup summary export: its text on the window background, as wide as
/// its longest line (wrapping at [`SETUP_SUMMARY_W`]) and as tall as the
/// text, scaled for the video canvas.
pub fn render_setup_summary_export(text: &str, theme: &xpr_ui_kit::theme::Theme, max_texture_side: usize) -> Result<Canvas, String> {
    // fonts exist only inside a pass
    let mut measure = Offscreen::new(theme, 1.0, max_texture_side);
    let mut natural = 0.0_f32;
    measure.render(Vec2::splat(100.0), 1, |root| {
        natural = text.lines().map(|l| xpr_ui_kit::widgets::text_width(root, l, &theme.body())).fold(0.0, f32::max);
    });
    let width = (natural.ceil() + 2.0 + 30.0).clamp(200.0, SETUP_SUMMARY_W);
    let (canvas, _, _) = render_for_video(theme, max_texture_side, Vec2::new(width, 4_000.0), 2, 0.75, |root, _| {
        let mut rect = Rect::NOTHING;
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| {
            rect = egui::Frame::new()
                .fill(theme.bg)
                .inner_margin(egui::Margin::same(15))
                .show(ui, |ui| {
                    ui.set_width(width - 30.0);
                    ui.add(egui::Label::new(egui::RichText::new(text).font(theme.body()).color(theme.text)).wrap());
                })
                .response
                .rect;
        });
        rect
    })?;
    Ok(canvas)
}

/// The route compare export: the active tab's content at
/// [`COMPARE_EXPORT_W`], on a canvas tall enough that nothing is cut off.
/// Long tabs stay at 1x rather than shrinking to fit the frame.
pub fn render_compare_export(compare: &mut crate::compare::CompareView, theme: &xpr_ui_kit::theme::Theme, cfg: &xpr_core::Config, max_texture_side: usize) -> Result<Canvas, String> {
    let size = Vec2::new(COMPARE_EXPORT_W, 16_000.0);
    let (canvas, _, _) = render_for_video(theme, max_texture_side, size, 2, 1.0, |root, assets| {
        let mut content = Rect::NOTHING;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme.bg)).show(root, |ui| {
            content = compare.export_ui(ui, theme, cfg, assets);
        });
        content
    })?;
    Ok(canvas)
}

/// `_get_mon_pairs_rect` / `_get_divider_x_in_base_frame`: the cards'
/// vertical extent (or one card's), split at the divider for the player /
/// enemy halves.
fn battle_crop(geo: &crate::battle_ui::Geometry, mode: ScreenshotMode, matchup_pos: Option<usize>) -> Option<Rect> {
    let base = geo.base_rect?;
    if geo.mon_pair_rects.is_empty() {
        return None;
    }
    let top = geo.mon_pair_rects.iter().map(|r| r.min.y).fold(f32::MAX, f32::min);
    let bottom = geo.mon_pair_rects.iter().map(|r| r.max.y).fold(f32::MIN, f32::max);
    let (mut x0, mut x1, mut y0, mut y1) = (base.min.x, base.max.x, top, bottom);
    if let Some(pos) = matchup_pos {
        let r = geo.mon_pair_rects.get(pos)?;
        (x0, x1, y0, y1) = (r.min.x, r.max.x, r.min.y, r.max.y);
    }
    match mode {
        ScreenshotMode::Full => {}
        ScreenshotMode::Player => x1 = geo.divider_x.map(|d| d.0).unwrap_or((x0 + x1) / 2.0),
        ScreenshotMode::Enemy => x0 = geo.divider_x.map(|d| d.1).unwrap_or((x0 + x1) / 2.0),
    }
    Some(Rect::from_min_max(egui::Pos2::new(x0, y0), egui::Pos2::new(x1, y1)))
}

// ---------------------------------------------------------------------------
// Framebuffer capture (smoke run only)
// ---------------------------------------------------------------------------

/// Crop a viewport screenshot (physical pixels) to `rect` (logical points)
/// and save it opaque. Only the unattended smoke run uses this.
pub fn save_cropped(image: &Arc<ColorImage>, pixels_per_point: f32, rect: Rect, out_path: &Path) -> Result<(), String> {
    let [w, h] = image.size;
    let x0 = ((rect.min.x * pixels_per_point).round().max(0.0) as usize).min(w);
    let y0 = ((rect.min.y * pixels_per_point).round().max(0.0) as usize).min(h);
    let x1 = ((rect.max.x * pixels_per_point).round().max(0.0) as usize).min(w);
    let y1 = ((rect.max.y * pixels_per_point).round().max(0.0) as usize).min(h);
    if x1 <= x0 || y1 <= y0 {
        return Err("empty screenshot region".to_string());
    }
    let mut out = image::RgbaImage::new((x1 - x0) as u32, (y1 - y0) as u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = image.pixels[y * w + x];
            out.put_pixel((x - x0) as u32, (y - y0) as u32, image::Rgba([p.r(), p.g(), p.b(), 255]));
        }
    }
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    out.save(out_path).map_err(|e| e.to_string())
}
