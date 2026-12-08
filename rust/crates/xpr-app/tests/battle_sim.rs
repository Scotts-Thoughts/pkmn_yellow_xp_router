//! The Pre-Event State's "Send to Battle Simulator" button, through a headless
//! `egui::Context`: there only while the simulator answers, and a click posts
//! the Pokémon the page shows.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{epaint, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use serde_json::{json, Value};

use xpr_app::assets::Assets;
use xpr_app::battle_sim::BattleSim;
use xpr_app::controller::MainController;
use xpr_app::event_details::{DetailsActions, EventDetails};
use xpr_app::screenshot::Offscreen;
use xpr_core::{Config, Paths};
use xpr_data::Registry;
use xpr_ui_kit::theme::Theme;

const LABEL: &str = "Send to Battle Simulator";

struct Harness {
    ctx: egui::Context,
    theme: Theme,
    cfg: Config,
    ctrl: MainController,
    details: EventDetails,
    assets: Assets,
    width: f32,
    texts: Vec<(String, Rect)>,
}

fn collect(shape: &epaint::Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        epaint::Shape::Text(t) => out.push((t.galley.text().to_string(), Rect::from_min_size(t.pos, t.galley.size()))),
        epaint::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

impl Harness {
    /// `route` with its first fight against `trainer` selected.
    fn new(route: &Path, trainer: &str, port: u16) -> Harness {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
        let cfg = Config::load(&xpr_app::scratch_config_path());
        let ctx = egui::Context::default();
        let mut theme = Theme::from_config(&cfg);
        theme.install_fonts(&ctx);
        theme.apply(&ctx);
        let registry = Arc::new(Registry::new(root.join("raw_pkmn_data"), PathBuf::new()));
        let mut ctrl = MainController::new(registry, Paths::new(root));
        ctrl.load_route(route);
        let is_it = |g: &xpr_engine::NodeId| ctrl.router.group(*g).unwrap().event_definition.trainer_def.as_ref().is_some_and(|t| t.trainer_name.contains(trainer));
        let fight = ctrl.router.all_groups().into_iter().find(is_it).expect("the fight");
        ctrl.select_new_events(vec![fight]);
        let _ = ctrl.take_signals();
        let mut details = EventDetails::new(&cfg);
        details.auto_switch = false;
        details.handle_selection(&cfg, &mut ctrl, &mut DetailsActions::default());
        details.battle_sim = Some(BattleSim::start(port, ctx.clone()));
        Harness { ctx, theme, cfg, ctrl, details, assets: Assets::new(), width: 1100.0, texts: Vec::new() }
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 900.0))), events, ..Default::default() };
        let Harness { ctx, theme, cfg, ctrl, details, assets, .. } = self;
        let mut out = ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| details.ui(ui, theme, cfg, ctrl, assets, &mut DetailsActions::default()));
        });
        let shapes = std::mem::take(&mut out.shapes);
        out.drop_without_applying_deltas();
        self.texts.clear();
        shapes.iter().for_each(|s| collect(&s.shape, &mut self.texts));
    }

    fn find(&self, text: &str) -> Option<Rect> {
        self.texts.iter().find(|(t, _)| t == text).map(|(_, r)| *r)
    }

    /// Draw until one of `texts` shows.
    fn wait_for(&mut self, texts: &[&str]) -> Rect {
        let started = Instant::now();
        loop {
            self.frame(vec![]);
            if let Some(r) = texts.iter().find_map(|t| self.find(t)) {
                return r;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "{texts:?} never showed: {:?}", self.texts.iter().map(|t| &t.0).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn click(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos), button(true)]);
        self.frame(vec![button(false)]);
    }

    fn picture(&mut self, path: &Path) {
        let mut off = Offscreen::new(&self.theme, 2.0, 8192);
        let size = Vec2::new(self.width, 420.0);
        let Harness { theme, cfg, ctrl, details, assets, .. } = self;
        *assets = Assets::new();
        let prims = off.render(size, 4, |root| {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme.bg)).show(root, |ui| details.ui(ui, theme, cfg, ctrl, assets, &mut DetailsActions::default()));
        });
        off.rasterize(&prims, Rect::from_min_size(Pos2::ZERO, size)).expect("rasterise").save(path).expect("write png");
        *assets = Assets::new();
    }
}

/// A stand-in simulator: answers `/status`, and hands over what is posted.
fn fake_sim(generations: Value) -> (u16, Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(n) = line.strip_prefix("Content-Length: ") {
                    length = n.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
                head += &line;
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let answer = if head.starts_with("GET /status") {
                json!({"app": "battlesim", "generations": generations})
            } else {
                assert!(head.starts_with("POST /pokemon") && head.contains("Content-Type: application/json"), "{head}");
                tx.send(serde_json::from_slice(&body).unwrap()).unwrap();
                json!({"ok": true, "applied": true, "message": "in"})
            }
            .to_string();
            write!(reader.get_mut(), "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}", answer.len()).unwrap();
        }
    });
    (port, rx)
}

fn test_route(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/test_data").join(name)
}

#[test]
fn no_button_while_the_simulator_is_closed() {
    // a port nothing listens on
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut h = Harness::new(&test_route("platinum_chimchar.json"), "Christine", port);
    std::thread::sleep(Duration::from_millis(600));
    h.frame(vec![]);
    assert!(h.find("Chimchar").or(h.find("Monferno")).is_some(), "the page is drawn");
    assert_eq!(h.find(LABEL), None);
}

#[test]
fn sends_the_pokemon_before_the_event() {
    let (port, posted) = fake_sim(json!([1, 2, 3, 4]));
    let mut h = Harness::new(&test_route("platinum_chimchar.json"), "Christine", port);
    let r = h.wait_for(&[LABEL]);
    h.click(r.center());
    let v = posted.recv_timeout(Duration::from_secs(5)).expect("posted");
    h.wait_for(&["Sent"]);
    let id = h.ctrl.get_single_selected_event_id(true).unwrap();
    let p = &h.ctrl.router.init_state_of(id).unwrap().solo_pkmn;
    assert_eq!((v["version"].as_str(), v["generation"].as_i64()), (Some("Platinum"), Some(4)));
    assert!(v["before"].as_str().unwrap().contains("Christine"), "{v}");
    let m = &v["pokemon"];
    assert_eq!((m["species"].as_str(), m["level"].as_i64(), m["exp"].as_i64()), (Some(p.species_def.name.as_str()), Some(p.cur_level), Some(p.cur_xp)));
    let moves: Vec<String> = p.move_list.iter().map(|x| x.clone().unwrap_or_default()).collect();
    assert_eq!(m["moves"], json!(moves));
    assert_eq!(m["nature"], json!([p.nature.0, p.nature.display_name()]));
    let (counted, all) = (&p.realized_stat_xp, &p.unrealized_stat_xp);
    assert_eq!(m["evs_counted"], json!([counted.hp, counted.attack, counted.defense, counted.speed, counted.special_attack, counted.special_defense]));
    assert_eq!(m["evs"], json!([all.hp, all.attack, all.defense, all.speed, all.special_attack, all.special_defense]));
    assert_eq!(m["ability"].as_str(), Some(p.ability.as_str()));
    assert!(v["pp"][0].is_i64(), "{v}");
}

#[test]
fn a_generation_the_simulator_lacks_cant_be_sent() {
    let (port, posted) = fake_sim(json!([1, 2, 3]));
    let mut h = Harness::new(&test_route("platinum_chimchar.json"), "Christine", port);
    let r = h.wait_for(&[LABEL]);
    h.click(r.center());
    assert!(posted.recv_timeout(Duration::from_millis(500)).is_err());
}

/// The real thing: `XPR_TEST_SIM_PORT` is a Battle Simulator's port (its test
/// `host_for_the_router`), `XPR_TEST_ROUTE` a route, `XPR_TEST_TRAINER` the
/// fight, `XPR_TEST_OUT` a folder for pictures of the page.
#[test]
#[ignore]
fn sends_to_a_running_simulator() {
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("set {n}"));
    let out = PathBuf::from(var("XPR_TEST_OUT"));
    let mut h = Harness::new(Path::new(&var("XPR_TEST_ROUTE")), &var("XPR_TEST_TRAINER"), var("XPR_TEST_SIM_PORT").parse().unwrap());
    let r = h.wait_for(&[LABEL]);
    h.picture(&out.join("router-button.png"));
    h.width = 620.0;
    h.picture(&out.join("router-button-narrow.png"));
    h.width = 1100.0;
    h.frame(vec![]);
    h.click(r.center());
    h.wait_for(&["Sent", "Sent, needs a battle"]);
    h.picture(&out.join("router-sent.png"));
}
