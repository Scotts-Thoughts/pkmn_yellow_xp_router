//! The read-only half of the Pre-Event State tab: the identity header card
//! and the Stats / Moves / Bag cards
//! (docs/rust_port/design/pre_event_state/SPEC.md §5.2–5.5).

use egui::{Align, Color32, FontId, Layout, Pos2, Rect, Sense, Ui, Vec2};

use xpr_data::model::{EnemyPkmn, StatBlock};
use xpr_data::{BadgeList, GenData};
use xpr_engine::{Inventory, RouteState};
use xpr_ui_kit::theme::Theme;
use xpr_ui_kit::widgets::{self, fmt_thousands, StyledButton, CARD_TITLE_H};

use crate::assets::Assets;
use crate::battle_sim::SimButton;
use crate::pp_ledger::{fmt_pp, PpChange, PpSnapshot};

/// Gap between cards.
pub const CARD_GAP: f32 = 12.0;
const TITLE_GAP: f32 = 6.0;
const STAT_ROW_H: f32 = 27.0;
const CARD_FOOTER_H: f32 = 24.0;
const MOVE_ROW_H: f32 = 34.0;
const MONEY_ROW_H: f32 = 34.0;
const BAG_ROW_H: f32 = 25.0;
const EMPTY_BAG_H: f32 = 72.0;
/// Bag rows drawn before the overflow row takes the last slot.
const MAX_BAG_ROWS: usize = 20;
/// Stored cards-row height meaning "expanded": clamped to the whole bag, so it
/// stays expanded as the bag grows.
const BAG_EXPANDED: f32 = 100_000.0;
/// Column widths of the stats table: (Now, from EVs, real / total).
const STAT_COLS_EV: [f32; 3] = [56.0, 78.0, 108.0];
const STAT_COLS_STATEXP: [f32; 3] = [56.0, 86.0, 118.0];

/// The header's right-hand "Before" block: the selected event and where it is.
#[derive(Clone, Debug, Default)]
pub struct BeforeInfo {
    pub label: String,
    pub location: Option<String>,
}

/// The last Pokémon shown; kept (with its badges and exp position) while
/// the selected event has no state, as the Python app did.
#[derive(Clone, Debug)]
pub struct LastPkmn {
    pub pkmn: EnemyPkmn,
    pub badges: BadgeList,
    pub cur_xp: i64,
    pub xp_to_next_level: i64,
    pub percent_xp_to_next_level: i64,
}

/// One inline text segment: (text, font, colour).
type Seg<'a> = (&'a str, FontId, Color32);

fn seg_width(ui: &Ui, segs: &[Seg], gap: f32) -> f32 {
    let mut w = 0.0;
    for (i, (t, f, _)) in segs.iter().enumerate() {
        if i > 0 {
            w += gap;
        }
        w += widgets::text_width(ui, t, f);
    }
    w
}

/// Paint `segs` left to right from `x`, vertically centred on `cy`.
fn paint_run(ui: &Ui, x: f32, cy: f32, segs: &[Seg], gap: f32) -> f32 {
    let mut cx = x;
    for (i, (t, f, c)) in segs.iter().enumerate() {
        if i > 0 {
            cx += gap;
        }
        let g = ui.fonts_mut(|fonts| fonts.layout_no_wrap(t.to_string(), f.clone(), *c));
        let size = g.size();
        ui.painter().galley(Pos2::new(cx, cy - size.y / 2.0), g, *c);
        cx += size.x;
    }
    cx - x
}

fn row_h(ui: &Ui, font: &FontId) -> f32 {
    ui.fonts_mut(|f| f.row_height(font))
}

// ---------------------------------------------------------------------------
// Identity header
// ---------------------------------------------------------------------------

/// Returns true when the Battle Simulator button (`sim`) was clicked.
#[allow(clippy::too_many_arguments)]
pub fn identity_header(ui: &mut Ui, theme: &Theme, gen: Option<&GenData>, last: Option<&LastPkmn>, has_state: bool, assets: &mut Assets, before: &BeforeInfo, sim: Option<&SimButton>) -> bool {
    let mut clicked_sim = false;
    let tile = 68.0;
    let pad = egui::Margin { left: 16, right: 16, top: 14, bottom: 14 };
    widgets::card(ui, theme, Some(pad), |ui| {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(Vec2::new(width, tile), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 16.0;
            // 1. icon tile
            let (tile_rect, _) = ui.allocate_exact_size(Vec2::splat(tile), Sense::hover());
            ui.painter().rect(tile_rect, egui::CornerRadius::same(12), theme.well_bg(), egui::Stroke::new(1.0_f32, theme.card_border()), egui::StrokeKind::Inside);
            if let Some(l) = last {
                if let Some(tex) = assets.pkmn_icon(ui.ctx(), &l.pkmn.name) {
                    let [w, h] = tex.size();
                    let (w, h) = (w as f32, h as f32);
                    let scale = (60.0 / w).min(60.0 / h);
                    let img = Rect::from_center_size(tile_rect.center(), Vec2::new(w * scale, h * scale));
                    ui.painter().image(tex.id(), img, Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
            }
            // 3. "Before" block (measured first so the main column knows its width)
            let bold = theme.body_bold();
            let body = theme.body();
            let caption = widgets::caption_galley(ui, "Before", theme.caption_font(), theme.secondary);
            let label_w = widgets::text_width(ui, &before.label, &bold);
            let loc_w = before.location.as_deref().map(|l| widgets::text_width(ui, l, &body)).unwrap_or(0.0);
            let before_w = caption.size().x.max(label_w).max(loc_w).min((width - tile - 32.0) * 0.5);
            let main_w = (ui.available_width() - before_w - 16.0).max(80.0);
            // 2. main column
            let name_font = theme.font_bold(16.5);
            let name_h = row_h(ui, &name_font).max(row_h(ui, &bold) + 4.0);
            let line_h = row_h(ui, &body).max(16.0);
            let cur_gen = gen.map(|g| g.get_generation()).unwrap_or(1);
            let show_meta = cur_gen >= 2 && last.is_some();
            let col_h = name_h + 6.0 + line_h + if show_meta { 6.0 + line_h } else { 0.0 };
            ui.allocate_ui_with_layout(Vec2::new(main_w, col_h), Layout::top_down(Align::Min), |ui| {
                ui.set_width(main_w);
                ui.spacing_mut().item_spacing.y = 6.0;
                let Some(l) = last else {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(main_w, name_h), Sense::hover());
                    widgets::col_text(ui, r, "No Pokémon", name_font.clone(), theme.secondary, Align::Min);
                    return;
                };
                let p = &l.pkmn;
                // row 1: name + level pill
                let (r, _) = ui.allocate_exact_size(Vec2::new(main_w, name_h), Sense::hover());
                let name_w = paint_run(ui, r.min.x, r.center().y, &[(&p.name, name_font.clone(), theme.text_strong())], 0.0);
                let pill_rect = Rect::from_min_size(Pos2::new(r.min.x + name_w + 10.0, r.min.y), Vec2::new(main_w - name_w - 10.0, name_h));
                let mut pill_ui = ui.new_child(egui::UiBuilder::new().max_rect(pill_rect).layout(Layout::left_to_right(Align::Center)));
                widgets::pill(&mut pill_ui, theme, &format!("Lv {}", p.level), theme.primary, theme.pill_bg(), theme.pill_border());
                // ... and the Battle Simulator button at the row's right end
                if let Some(b) = sim {
                    let mut left = pill_ui.available_rect_before_wrap();
                    left.min.x += 10.0;
                    clicked_sim = sim_button(ui, theme, left, b);
                }
                // row 2: ability · nature · held item
                if show_meta {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(main_w, line_h), Sense::hover());
                    let held = format!("Held item: {}", p.held_item.as_deref().filter(|h| !h.is_empty()).unwrap_or("none"));
                    let nature = p.nature.display_name();
                    let mut segs: Vec<Seg> = Vec::new();
                    if cur_gen >= 3 {
                        segs.push((&p.ability, body.clone(), theme.text));
                        segs.push(("·", body.clone(), theme.secondary));
                        segs.push((&nature, body.clone(), theme.text));
                        segs.push(("·", body.clone(), theme.secondary));
                    }
                    segs.push((&held, body.clone(), theme.secondary));
                    paint_run(ui, r.min.x, r.center().y, &segs, 8.0);
                }
                // row 3: exp line with the progress bar
                let (r, _) = ui.allocate_exact_size(Vec2::new(main_w, line_h), Sense::hover());
                let exp = fmt_thousands(l.cur_xp);
                let left: [Seg; 2] = [("Exp", body.clone(), theme.secondary), (&exp, bold.clone(), theme.text)];
                let left_w = paint_run(ui, r.min.x, r.center().y, &left, 4.0);
                if has_state {
                    let (right, fraction): (Vec<Seg>, f32) = if l.xp_to_next_level <= 0 {
                        (vec![("Max level", body.clone(), theme.secondary)], 1.0)
                    } else {
                        (Vec::new(), (1.0 - l.percent_xp_to_next_level as f32 / 100.0).clamp(0.0, 1.0))
                    };
                    let to_next = fmt_thousands(l.xp_to_next_level);
                    let to_lv = format!("to Lv {}", p.level + 1);
                    let right: Vec<Seg> = if right.is_empty() { vec![(&to_next, bold.clone(), theme.text), (&to_lv, body.clone(), theme.secondary)] } else { right };
                    let right_w = seg_width(ui, &right, 4.0);
                    paint_run(ui, r.max.x - right_w, r.center().y, &right, 4.0);
                    let bar = Rect::from_min_max(Pos2::new(r.min.x + left_w + 10.0, r.center().y - 3.0), Pos2::new(r.max.x - right_w - 10.0, r.center().y + 3.0));
                    if bar.width() > 0.0 {
                        widgets::paint_progress_bar(ui, bar, fraction, theme.primary, theme.subtle_border);
                    }
                }
            });
            // 3. "Before" block, right-aligned and vertically centred
            let cap_h = caption.size().y;
            let before_h = cap_h + 3.0 + row_h(ui, &bold) + if before.location.is_some() { 3.0 + row_h(ui, &body) } else { 0.0 };
            let x1 = ui.max_rect().max.x;
            let x0 = x1 - before_w;
            let (region, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(before_w), tile), Sense::hover());
            let _ = region;
            let cy0 = tile_rect.center().y - before_h / 2.0;
            ui.painter().galley(Pos2::new(x1 - caption.size().x, cy0), caption.clone(), theme.secondary);
            let mut y = cy0 + cap_h + 3.0;
            let label = widgets::elide(ui, &before.label, &bold, before_w);
            widgets::col_text(ui, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(before_w, row_h(ui, &bold))), &label, bold.clone(), theme.header, Align::Max);
            if let Some(loc) = &before.location {
                y += row_h(ui, &bold) + 3.0;
                let loc = widgets::elide(ui, loc, &body, before_w);
                widgets::col_text(ui, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(before_w, row_h(ui, &body))), &loc, body.clone(), theme.secondary, Align::Max);
            }
        });
    });
    clicked_sim
}

/// The "Send to Battle Simulator" button, right-aligned in `area` (its short
/// label where the full one doesn't fit). True when clicked.
fn sim_button(ui: &mut Ui, theme: &Theme, area: Rect, b: &SimButton) -> bool {
    let font = theme.body();
    let pad = Vec2::new(10.0, 2.0);
    let fits = |t: &str| widgets::text_width(ui, t, &font) + 2.0 * pad.x + 2.0 <= area.width();
    let label = if fits(b.label) { b.label } else { b.short };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    let r = StyledButton::new(theme, egui::RichText::new(label).font(font)).enabled(b.enabled).padding(pad).min_size(Vec2::new(0.0, area.height())).show(&mut child);
    let clicked = r.clicked();
    if !b.hover.is_empty() {
        r.on_hover_text(&b.hover).on_disabled_hover_text(&b.hover);
    }
    clicked
}

// ---------------------------------------------------------------------------
// Stats card
// ---------------------------------------------------------------------------

struct StatRow {
    name: &'static str,
    now: i64,
    boosted: bool,
    gain: Option<i64>,
    realized: Option<i64>,
    total: Option<i64>,
}

fn stat_vals(gen1: bool, sb: &StatBlock) -> Vec<i64> {
    if gen1 {
        vec![sb.hp, sb.attack, sb.defense, sb.special_attack, sb.speed]
    } else {
        vec![sb.hp, sb.attack, sb.defense, sb.special_attack, sb.special_defense, sb.speed]
    }
}

/// The badge-boost markers of `pkmn.cur_stats` (including the Gen 2 Sp. Def
/// rule: no marker when the boost is ignored for the mon's Sp. Atk).
fn boost_flags(gen: &GenData, pkmn: &EnemyPkmn, badges: &BadgeList) -> Vec<bool> {
    let cur_gen = gen.get_generation();
    let spd = if badges.is_special_defense_boosted() {
        if cur_gen == 2 {
            let unboosted = pkmn.base_stats.calc_level_stats(pkmn.level, &pkmn.dvs, &pkmn.stat_xp, &gen.make_badge_list(), pkmn.nature, None).special_attack;
            !xpr_data::stats::should_ignore_spd_badge_boost(unboosted)
        } else {
            true
        }
    } else {
        false
    };
    if cur_gen == 1 {
        vec![false, badges.is_attack_boosted(), badges.is_defense_boosted(), badges.is_special_attack_boosted(), badges.is_speed_boosted()]
    } else {
        vec![false, badges.is_attack_boosted(), badges.is_defense_boosted(), badges.is_special_attack_boosted(), spd, badges.is_speed_boosted()]
    }
}

fn stat_rows(gen: &GenData, last: &LastPkmn, state: Option<&RouteState>) -> Vec<StatRow> {
    let gen1 = gen.get_generation() == 1;
    let names: &[&'static str] = if gen1 { &["HP", "Attack", "Defense", "Special", "Speed"] } else { &["HP", "Attack", "Defense", "Sp. Atk", "Sp. Def", "Speed"] };
    let now = stat_vals(gen1, &last.pkmn.cur_stats);
    let boosted = boost_flags(gen, &last.pkmn, &last.badges);
    // EV columns are unknown (`—`) without a state
    let opt = |sb: Option<StatBlock>| -> Vec<Option<i64>> {
        match sb {
            Some(sb) => stat_vals(gen1, &sb).into_iter().map(Some).collect(),
            None => vec![None; names.len()],
        }
    };
    let gain = opt(state.map(|s| s.solo_pkmn.get_net_gain_from_stat_xp(&s.badges)));
    let realized = opt(state.map(|s| s.solo_pkmn.realized_stat_xp));
    let total = opt(state.map(|s| s.solo_pkmn.unrealized_stat_xp));
    names
        .iter()
        .enumerate()
        .map(|(i, n)| StatRow { name: n, now: now[i], boosted: boosted[i], gain: gain[i], realized: realized[i], total: total[i] })
        .collect()
}

fn stats_inner_height(rows: usize) -> f32 {
    CARD_TITLE_H + TITLE_GAP + rows as f32 * STAT_ROW_H + CARD_FOOTER_H
}

/// Draws the Stats card; returns true when the "EVs real / total" column was
/// clicked this frame, so the caller can offer an EV override at this point.
pub fn stats_card(ui: &mut Ui, theme: &Theme, gen: Option<&GenData>, last: Option<&LastPkmn>, state: Option<&RouteState>, min_inner_h: f32) -> bool {
    let mut clicked_evs = false;
    widgets::card(ui, theme, None, |ui| {
        ui.set_min_height(min_inner_h);
        ui.spacing_mut().item_spacing.y = 0.0;
        let cur_gen = gen.map(|g| g.get_generation()).unwrap_or(3);
        let (heads, cols): ([&str; 3], [f32; 3]) = if cur_gen >= 3 {
            (["Now", "from EVs", "EVs real / total"], STAT_COLS_EV)
        } else {
            (["Now", "from StatExp", "StatExp real / total"], STAT_COLS_STATEXP)
        };
        let title = widgets::card_title(ui, theme, "Stats", None);
        // column heads, right-aligned over their columns
        let mut x = title.max.x;
        for (head, w) in heads.iter().zip(cols.iter()).rev() {
            let cell = Rect::from_min_max(Pos2::new(x - w, title.min.y), Pos2::new(x, title.max.y));
            widgets::col_text(ui, cell, head, theme.caption_font(), theme.secondary, Align::Max);
            x -= w;
        }
        ui.add_space(TITLE_GAP);
        let rows: Vec<StatRow> = match (gen, last) {
            (Some(g), Some(l)) => stat_rows(g, l, state),
            _ => Vec::new(),
        };
        let now_font = theme.font_bold(10.5);
        let body = theme.body();
        let divider = theme.row_divider();
        let dash = "—";
        for row in &rows {
            let r = widgets::table_row(ui, STAT_ROW_H, Some(divider));
            let mut x = r.max.x;
            // real / total
            let cell = Rect::from_min_max(Pos2::new(x - cols[2], r.min.y), Pos2::new(x, r.max.y));
            let rt = match (row.realized, row.total) {
                (Some(a), Some(b)) => format!("{} / {}", fmt_thousands(a), fmt_thousands(b)),
                _ => dash.to_string(),
            };
            if state.is_some() {
                let resp = ui.interact(cell, ui.scope_id().with(("ev_cell", row.name)), Sense::click());
                if resp.clicked() {
                    clicked_evs = true;
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Override the EVs from this point on");
            }
            widgets::col_text(ui, cell, &rt, body.clone(), theme.secondary, Align::Max);
            x -= cols[2];
            // from EVs
            let cell = Rect::from_min_max(Pos2::new(x - cols[1], r.min.y), Pos2::new(x, r.max.y));
            let gain = match row.gain {
                Some(g) => format!("{:+}", g),
                None => dash.to_string(),
            };
            widgets::col_text(ui, cell, &gain, body.clone(), theme.secondary, Align::Max);
            x -= cols[1];
            // Now (+ badge-boost dot)
            let cell = Rect::from_min_max(Pos2::new(x - cols[0], r.min.y), Pos2::new(x, r.max.y));
            let now = row.now.to_string();
            widgets::col_text(ui, cell, &now, now_font.clone(), theme.text_strong(), Align::Max);
            if row.boosted {
                let vw = widgets::text_width(ui, &now, &now_font);
                ui.painter().circle_filled(Pos2::new(cell.max.x - vw - 5.0 - 3.0, cell.center().y), 3.0, theme.header);
            }
            x -= cols[0];
            // name
            let cell = Rect::from_min_max(Pos2::new(r.min.x, r.min.y), Pos2::new(x, r.max.y));
            widgets::col_text(ui, cell, row.name, body.clone(), theme.text, Align::Min);
        }
        // footer: left text (badge-boost / no-EVs note) and the right-aligned
        // badges list must never overlap, so the right side is elided to
        // whatever width the left side leaves it.
        let r = widgets::table_row(ui, CARD_FOOTER_H, Some(divider));
        let cap = theme.caption_font();
        let any_boost = rows.iter().any(|r| r.boosted);
        let no_evs = state.is_some() && !rows.is_empty() && rows.iter().all(|r| r.total == Some(0));
        let cell = Rect::from_min_max(Pos2::new(r.min.x, r.min.y + 4.0), r.max);
        let left_w = if any_boost {
            ui.painter().circle_filled(Pos2::new(cell.min.x + 3.0, cell.center().y), 3.0, theme.header);
            let text_cell = Rect::from_min_max(Pos2::new(cell.min.x + 11.0, cell.min.y), cell.max);
            widgets::col_text(ui, text_cell, "Badge boost applied", cap.clone(), theme.secondary, Align::Min);
            11.0 + widgets::text_width(ui, "Badge boost applied", &cap)
        } else if no_evs {
            widgets::col_text(ui, cell, "No EVs earned yet", cap.clone(), theme.secondary, Align::Min);
            widgets::text_width(ui, "No EVs earned yet", &cap)
        } else {
            0.0
        };
        let badges_text = match last {
            Some(l) if l.badges.num_badges() > 0 => l.badges.to_short_string(),
            _ => "Badges: none".to_string(),
        };
        let right_max_w = (cell.width() - left_w - 12.0).max(20.0);
        let shown = widgets::elide(ui, &badges_text, &cap, right_max_w);
        widgets::col_text(ui, cell, &shown, cap, theme.secondary, Align::Max);
    });
    clicked_evs
}

// ---------------------------------------------------------------------------
// Moves card
// ---------------------------------------------------------------------------

/// What the Moves card shows about PP (an owned copy of the ledger's view of
/// the selected event, see `pp_ledger`).
#[derive(Clone, Debug, Default)]
pub struct MovesPp {
    pub snapshot: PpSnapshot,
    /// PP the selected fight (or matchup) spends per slot.
    pub spend: Option<[i64; 4]>,
    /// Each slot's history since it was last full.
    pub history: [Vec<PpChange>; 4],
    /// PP items in the bag before the event, and whether each acts on one
    /// move (Ether) rather than all of them (Elixir).
    pub bag_items: Vec<(String, bool)>,
}

fn moves_inner_height() -> f32 {
    CARD_TITLE_H + TITLE_GAP + 4.0 * MOVE_ROW_H
}

const PIP_R: f32 = 2.0;
const PIP_STEP: f32 = 6.0;

/// The right-hand `cur / max` block of a move row (and its PP-Up pips);
/// returns its width.
fn paint_pp(ui: &Ui, theme: &Theme, r: Rect, pp: &crate::pp_ledger::SlotPp, spend: i64) -> f32 {
    let font = theme.body_bold();
    let text = format!("{} / {}", fmt_pp(pp.cur), pp.max);
    let color = if pp.cur <= 0 {
        theme.failure
    } else if spend > pp.cur {
        theme.warning
    } else {
        theme.secondary
    };
    let tw = widgets::text_width(ui, &text, &font);
    widgets::col_text(ui, r, &text, font, color, Align::Max);
    let mut w = tw;
    if pp.pp_ups > 0 {
        let x0 = r.max.x - tw - 8.0 - PIP_STEP * f32::from(pp.pp_ups.min(3)) + PIP_R;
        for i in 0..pp.pp_ups.min(3) {
            ui.painter().circle_filled(Pos2::new(x0 + PIP_STEP * f32::from(i), r.center().y), PIP_R, theme.secondary);
        }
        w += 8.0 + PIP_STEP * f32::from(pp.pp_ups.min(3));
    }
    w
}

/// Hover text for a move row: the PP numbers and what happened to them since
/// the move was last full.
fn pp_tooltip(ui: &mut Ui, theme: &Theme, pp: &crate::pp_ledger::SlotPp, spend: i64, history: &[PpChange]) {
    ui.set_max_width(360.0);
    let mut head = format!("{}: {} / {} PP", pp.move_name, fmt_pp(pp.cur), pp.max);
    if pp.pp_ups > 0 {
        head.push_str(&format!(" ({} PP Up{})", pp.pp_ups, if pp.pp_ups == 1 { "" } else { "s" }));
    }
    widgets::label(ui, theme, head);
    if spend > 0 {
        widgets::label(ui, theme, format!("This event uses {}", spend));
    }
    // the most recent lines matter most; long histories keep their start
    const MAX_LINES: usize = 14;
    let lines: Vec<&PpChange> = if history.len() > MAX_LINES {
        history.iter().take(1).chain(history.iter().skip(history.len() - (MAX_LINES - 1))).collect()
    } else {
        history.iter().collect()
    };
    for (i, c) in lines.iter().enumerate() {
        if i == 1 && history.len() > MAX_LINES {
            widgets::label(ui, theme, format!("… {} more", history.len() - MAX_LINES));
        }
        let line = match c.amount {
            None => c.text.clone(),
            Some(a) if a >= 0 => format!("+{}  {}", a, c.text),
            Some(a) => format!("{}  {}", fmt_pp(a), c.text),
        };
        widgets::label(ui, theme, line);
    }
}

/// Draws the Moves card; returns the slot (0-3) clicked this frame, if any,
/// so the caller can offer to replace it via a Tutor event, and a PP item
/// picked from a row's menu (item, target move) to use before the event.
pub fn moves_card(ui: &mut Ui, theme: &Theme, last: Option<&LastPkmn>, pp: Option<&MovesPp>, min_inner_h: f32) -> (Option<i64>, Option<(String, Option<String>)>) {
    let mut moves: Vec<String> = last.map(|l| l.pkmn.move_list.iter().map(|m| m.clone().unwrap_or_default()).collect()).unwrap_or_default();
    moves.truncate(4);
    while moves.len() < 4 {
        moves.push(String::new());
    }
    let n = moves.iter().filter(|m| !m.is_empty()).count();
    let can_click = last.is_some();
    let mut clicked_slot: Option<i64> = None;
    let mut use_item: Option<(String, Option<String>)> = None;
    widgets::card(ui, theme, None, |ui| {
        ui.set_min_height(min_inner_h);
        ui.spacing_mut().item_spacing.y = 0.0;
        widgets::card_title(ui, theme, "Moves", Some(&format!("{} of 4", n)));
        ui.add_space(TITLE_GAP);
        let divider = theme.row_divider();
        for (i, m) in moves.iter().enumerate() {
            let r = widgets::table_row(ui, MOVE_ROW_H, Some(divider));
            let slot_pp = pp.and_then(|p| p.snapshot.slots[i].as_ref()).filter(|s| !m.is_empty() && s.move_name == *m);
            let spend = pp.and_then(|p| p.spend).map(|s| s[i]).unwrap_or(0);
            if can_click {
                let mut resp = ui.interact(r, ui.scope_id().with(("move_row", i)), Sense::click());
                if resp.clicked() {
                    clicked_slot = Some(i as i64);
                }
                resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if let (Some(sp), Some(p)) = (slot_pp, pp) {
                    let history = &p.history[i];
                    resp = resp.on_hover_ui(|ui| pp_tooltip(ui, theme, sp, spend, history));
                    // PP items from the bag, used on this move before the event
                    if !p.bag_items.is_empty() {
                        resp.context_menu(|ui| {
                            for (item, targeted) in &p.bag_items {
                                let text = if *targeted { format!("Use {} on {}", item, m) } else { format!("Use {}", item) };
                                if widgets::menu_item(ui, theme, &text, "", true) {
                                    use_item = Some((item.clone(), targeted.then(|| m.clone())));
                                }
                            }
                        });
                    }
                }
            }
            let slot = Rect::from_min_max(r.min, Pos2::new(r.min.x + 14.0, r.max.y));
            widgets::col_text(ui, slot, &(i + 1).to_string(), theme.caption_font(), theme.secondary, Align::Min);
            let mut cell = Rect::from_min_max(Pos2::new(r.min.x + 24.0, r.min.y), r.max);
            if let Some(sp) = slot_pp {
                let w = paint_pp(ui, theme, cell, sp, spend);
                cell.max.x -= w + 10.0;
            }
            if m.is_empty() {
                widgets::col_text(ui, cell, "—", theme.body(), theme.secondary, Align::Min);
            } else {
                let shown = widgets::elide(ui, m, &theme.body_bold(), cell.width().max(0.0));
                widgets::col_text(ui, cell, &shown, theme.body_bold(), theme.text_strong(), Align::Min);
            }
        }
    });
    (clicked_slot, use_item)
}

// ---------------------------------------------------------------------------
// Bag card
// ---------------------------------------------------------------------------

/// The rows the bag card draws: `(slot label, quantity, name)`; the overflow
/// row has no quantity.
fn bag_rows(inv: &Inventory) -> Vec<(String, Option<i64>, String)> {
    let n = inv.cur_items.len();
    let too_many = n > MAX_BAG_ROWS;
    let mut out = Vec::new();
    for (idx, it) in inv.cur_items.iter().enumerate().take(MAX_BAG_ROWS) {
        if too_many && idx == MAX_BAG_ROWS - 1 {
            out.push((format!("{:0>2}+", idx + 1), None, "More items…".to_string()));
        } else {
            out.push((format!("{:0>2}", idx + 1), Some(it.num), it.base_item.name.clone()));
        }
    }
    out
}

/// Inner height of a Bag card that shows every row.
fn bag_full_height(inventory: Option<&Inventory>) -> f32 {
    let rows = inventory.map(|i| i.cur_items.len().min(MAX_BAG_ROWS)).unwrap_or(0);
    let body = if rows == 0 { EMPTY_BAG_H } else { rows as f32 * BAG_ROW_H };
    CARD_TITLE_H + TITLE_GAP + MONEY_ROW_H + body
}

/// Draws the Bag card at exactly `inner_h`; rows that don't fit scroll
/// inside it. `expanded` is `Some` when the card can't show the whole bag at
/// its default height: the title then has an Expand / Collapse button.
/// Returns true when that button was clicked.
pub fn bag_card(ui: &mut Ui, theme: &Theme, inventory: Option<&Inventory>, inner_h: f32, expanded: Option<bool>) -> bool {
    let rows = inventory.map(bag_rows).unwrap_or_default();
    let n_items = inventory.map(|i| i.cur_items.len()).unwrap_or(0).min(MAX_BAG_ROWS);
    let money = inventory.map(|i| i.cur_money).unwrap_or(0);
    let mut toggled = false;
    widgets::card(ui, theme, None, |ui| {
        ui.set_min_height(inner_h);
        ui.spacing_mut().item_spacing.y = 0.0;
        let caption = format!("{} of {} slots", n_items, MAX_BAG_ROWS);
        let title = widgets::card_title(ui, theme, "Bag", Some(&caption));
        if let Some(expanded) = expanded {
            let cap_w = widgets::text_width(ui, &caption, &theme.caption_font());
            let left = title.min.x + 40.0;
            let r = Rect::from_min_max(Pos2::new(left, title.min.y), Pos2::new((title.max.x - cap_w - 8.0).max(left), title.max.y));
            let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::right_to_left(Align::Center)));
            let (text, tip) = if expanded { ("Collapse", "Fit the bag to the Stats and Moves cards") } else { ("Expand", "Show the whole bag") };
            let resp = widgets::StyledButton::new(theme, text).min_size(Vec2::new(0.0, 20.0)).padding(Vec2::new(6.0, 1.0)).show(&mut bui);
            toggled = resp.on_hover_text(tip).clicked();
        }
        ui.add_space(TITLE_GAP);
        let divider = theme.row_divider();
        let r = widgets::table_row(ui, MONEY_ROW_H, Some(divider));
        widgets::col_text(ui, r, "Money", theme.body(), theme.secondary, Align::Min);
        widgets::col_text(ui, r, &format!("${}", fmt_thousands(money)), theme.font_bold(13.5), theme.text_strong(), Align::Max);
        if rows.is_empty() {
            // centred empty state filling the rest of the card
            let h = (inner_h - CARD_TITLE_H - TITLE_GAP - MONEY_ROW_H).max(EMPTY_BAG_H);
            let r = widgets::table_row(ui, h, Some(divider));
            let text = "Bag is empty before this event";
            let tw = row_h(ui, &theme.body());
            let block_h = 26.0 + 6.0 + tw;
            let top = r.center().y - block_h / 2.0;
            let icon = Rect::from_min_size(Pos2::new(r.center().x - 13.0, top), Vec2::splat(26.0));
            widgets::paint_bag_glyph(ui, icon, theme.icon_stroke());
            let cell = Rect::from_min_max(Pos2::new(r.min.x, top + 26.0 + 6.0), Pos2::new(r.max.x, top + block_h));
            widgets::col_text(ui, cell, text, theme.body(), theme.secondary, Align::Center);
            return;
        }
        let list_h = (inner_h - CARD_TITLE_H - TITLE_GAP - MONEY_ROW_H).max(BAG_ROW_H);
        let area = egui::ScrollArea::vertical().id_salt("pre_state_bag").max_height(list_h).auto_shrink([false, true]);
        widgets::show_scroll(ui, area, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (slot, qty, name) in &rows {
                let r = widgets::table_row(ui, BAG_ROW_H, Some(divider));
                let slot_cell = Rect::from_min_max(r.min, Pos2::new(r.min.x + 18.0, r.max.y));
                widgets::col_text(ui, slot_cell, slot, theme.caption_font(), theme.secondary, Align::Min);
                let qty_cell = Rect::from_min_max(Pos2::new(r.min.x + 18.0 + 10.0, r.min.y), Pos2::new(r.min.x + 18.0 + 10.0 + 26.0, r.max.y));
                if let Some(q) = qty {
                    widgets::col_text(ui, qty_cell, &format!("{}×", q), theme.body(), theme.secondary, Align::Max);
                }
                let name_cell = Rect::from_min_max(Pos2::new(qty_cell.max.x + 10.0, r.min.y), r.max);
                let shown = widgets::elide(ui, name, &theme.body(), name_cell.width());
                let color = if qty.is_some() { theme.contrast } else { theme.secondary };
                widgets::col_text(ui, name_cell, &shown, theme.body(), color, Align::Min);
            }
        });
    });
    toggled
}

/// The draggable gap under the cards row: drag it to resize the row (and so
/// how much of the bag shows), double-click it to reset. It takes the place
/// of the usual gap below the cards.
fn bag_resize_handle(ui: &mut Ui, theme: &Theme, resizable: bool) -> egui::Response {
    let sense = if resizable { Sense::click_and_drag() } else { Sense::hover() };
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), CARD_GAP), sense);
    if !resizable {
        return resp;
    }
    let active = resp.hovered() || resp.dragged();
    let grip = Rect::from_center_size(r.center(), Vec2::new(36.0, 4.0));
    let color = if active { theme.secondary } else { theme.card_border() };
    ui.painter().rect_filled(grip, egui::CornerRadius::same(2), color);
    resp.on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text("Drag to show more or less of the bag; double-click to reset")
}

// ---------------------------------------------------------------------------
// The whole read-only block
// ---------------------------------------------------------------------------

/// Header card + the cards row. Updates `last_pkmn` from `state` when there
/// is one, and otherwise keeps showing the last mon (with `—` in the EV
/// columns and an empty bag).
/// What the Pre-Event State cards were clicked on this frame.
#[derive(Clone, Debug, Default)]
pub struct StateViewerClicks {
    /// a move slot (0-3) of the Moves card
    pub move_slot: Option<i64>,
    /// the "EVs real / total" column of the Stats card
    pub evs: bool,
    /// a PP item picked from a move row's menu: (item, target move)
    pub use_pp_item: Option<(String, Option<String>)>,
    /// the cards-row height the user settled on (Expand / Collapse, or the
    /// end of a drag), to save; `Some(None)` is the default height
    pub bag_height: Option<Option<f32>>,
    /// the header's Battle Simulator button
    pub send_to_sim: bool,
}

/// `bag_h` is the cards-row height the user picked (dragged or expanded);
/// `None` fits the row to the Stats and Moves cards. It is updated live
/// while the resize handle is dragged.
#[allow(clippy::too_many_arguments)]
pub fn state_viewer(ui: &mut Ui, theme: &Theme, gen: Option<&GenData>, state: Option<&RouteState>, pp: Option<&MovesPp>, last_pkmn: &mut Option<LastPkmn>, bag_h: &mut Option<f32>, assets: &mut Assets, before: &BeforeInfo, sim: Option<&SimButton>) -> StateViewerClicks {
    if let Some(s) = state {
        *last_pkmn = Some(LastPkmn {
            pkmn: s.solo_pkmn.get_pkmn_obj(&s.badges, None),
            badges: s.badges.clone(),
            cur_xp: s.solo_pkmn.cur_xp,
            xp_to_next_level: s.solo_pkmn.xp_to_next_level,
            percent_xp_to_next_level: s.solo_pkmn.percent_xp_to_next_level,
        });
    }
    let last = last_pkmn.as_ref();
    let send_to_sim = identity_header(ui, theme, gen, last, state.is_some(), assets, before, sim);
    ui.add_space(CARD_GAP);

    let n_stat_rows = if gen.map(|g| g.get_generation()).unwrap_or(3) == 1 { 5 } else { 6 };
    // Stats and Moves always show everything; by default the bag matches
    // their height and scrolls, but the user can drag the row taller (up to
    // the whole bag) or expand it.
    let fit_h = stats_inner_height(n_stat_rows).max(moves_inner_height());
    let inventory = state.map(|s| &s.inventory);
    let full_h = bag_full_height(inventory).max(fit_h);
    let resizable = full_h > fit_h + 0.5;
    let h = bag_h.map(|v| v.clamp(fit_h, full_h)).unwrap_or(fit_h);
    let expanded = resizable.then_some(h >= full_h - 0.5);
    let mut toggled = false;
    let content_w = ui.available_width();
    let two_rows = content_w - 2.0 * CARD_GAP < 360.0 + 180.0 + 240.0;
    let column = |ui: &mut Ui, w: f32, add: &mut dyn FnMut(&mut Ui)| {
        ui.allocate_ui_with_layout(Vec2::new(w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(w);
            add(ui);
        });
    };
    let mut clicks = StateViewerClicks { send_to_sim, ..Default::default() };
    if two_rows {
        let avail = content_w - CARD_GAP;
        let stats_w = (avail * 0.65).max(360.0);
        let moves_w = (avail - stats_w).max(180.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            column(ui, stats_w, &mut |ui| clicks.evs = stats_card(ui, theme, gen, last, state, fit_h));
            column(ui, moves_w, &mut |ui| (clicks.move_slot, clicks.use_pp_item) = moves_card(ui, theme, last, pp, fit_h));
        });
        ui.add_space(CARD_GAP);
        toggled = bag_card(ui, theme, inventory, h, expanded);
    } else {
        let avail = content_w - 2.0 * CARD_GAP;
        let stats_w = (avail * 0.443).max(360.0);
        let moves_w = (avail * 0.237).max(180.0);
        let bag_w = (avail - stats_w - moves_w).max(240.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            column(ui, stats_w, &mut |ui| clicks.evs = stats_card(ui, theme, gen, last, state, h));
            column(ui, moves_w, &mut |ui| (clicks.move_slot, clicks.use_pp_item) = moves_card(ui, theme, last, pp, h));
            column(ui, bag_w, &mut |ui| toggled = bag_card(ui, theme, inventory, h, expanded));
        });
    }
    let handle = bag_resize_handle(ui, theme, resizable);
    if toggled {
        *bag_h = if expanded == Some(true) { None } else { Some(BAG_EXPANDED) };
        clicks.bag_height = Some(*bag_h);
    } else if handle.double_clicked() {
        *bag_h = None;
        clicks.bag_height = Some(None);
    } else if handle.dragged() {
        *bag_h = Some((h + handle.drag_delta().y).clamp(fit_h, full_h));
    } else if handle.drag_stopped() {
        // snap the ends to "default" and "expanded"
        *bag_h = match *bag_h {
            Some(v) if v <= fit_h + 0.5 => None,
            Some(v) if v >= full_h - 0.5 => Some(BAG_EXPANDED),
            other => other,
        };
        clicks.bag_height = Some(*bag_h);
    }
    clicks
}
