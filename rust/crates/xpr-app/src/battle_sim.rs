//! The link to Battle Simulator (`K:\Programs\battle_simulator`) running on this PC: whether it is
//! open, and sending it the solo Pokémon before the selected event (the **Send to Battle
//! Simulator** button of the Pre-Event State header, shown only while it is open).
//!
//! The simulator listens on `http://127.0.0.1:30162` (its `crates/gui/src/router_link.rs`):
//! `GET /status` says it is there, `POST /pokemon` takes the JSON of [`payload`]
//! (its `crates/route/src/sent.rs`) and answers `{ok, applied, message}`.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use xpr_data::model::StatBlock;
use xpr_data::GenData;
use xpr_engine::RouteState;

use crate::pp_ledger::PpSnapshot;

pub const PORT: u16 = 30162;
/// How often the simulator is looked for.
const POLL: Duration = Duration::from_secs(2);
/// How long the button shows what came of the last send.
const SHOW_RESULT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq)]
enum Sending {
    Idle,
    Busy,
    /// When, whether it arrived, whether it is in the loaded battle, and what the simulator said.
    Done { at: Instant, ok: bool, applied: bool, message: String },
}

struct Shared {
    /// The generations the running simulator takes; `None` while it isn't running.
    open: Option<Vec<u8>>,
    sending: Sending,
}

/// What the button shows this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct SimButton {
    pub label: &'static str,
    /// The label where the header has no room for the full one.
    pub short: &'static str,
    pub hover: String,
    pub enabled: bool,
}

pub struct BattleSim {
    shared: Arc<Mutex<Shared>>,
    port: u16,
    ctx: egui::Context,
}

impl BattleSim {
    /// Look for the simulator on `port` from a thread of its own, waking `ctx` when it opens or
    /// closes. The thread ends when this is dropped.
    pub fn start(port: u16, ctx: egui::Context) -> BattleSim {
        let shared = Arc::new(Mutex::new(Shared { open: None, sending: Sending::Idle }));
        let weak = Arc::downgrade(&shared);
        let ctx2 = ctx.clone();
        let spawned = std::thread::Builder::new().name("battle-sim-link".into()).spawn(move || loop {
            let open = status(port);
            let Some(shared) = weak.upgrade() else { return };
            let changed = {
                let mut s = shared.lock().unwrap();
                let changed = s.open != open;
                s.open = open;
                changed
            };
            drop(shared);
            if changed {
                ctx2.request_repaint();
            }
            std::thread::sleep(POLL);
        });
        if let Err(e) = spawned {
            log::error!("Battle Simulator link: {}", e);
        }
        BattleSim { shared, port, ctx }
    }

    /// The button for a Pokémon of generation `gen`, or `None` while the simulator isn't open.
    pub fn button(&self, gen: u8) -> Option<SimButton> {
        let mut s = self.shared.lock().unwrap();
        let open = s.open.clone()?;
        if let Sending::Done { at, .. } = &s.sending {
            match SHOW_RESULT.checked_sub(at.elapsed()) {
                Some(left) => self.ctx.request_repaint_after(left),
                None => s.sending = Sending::Idle,
            }
        }
        let b = |label, short, hover: &str, enabled| Some(SimButton { label, short, hover: hover.to_string(), enabled });
        match &s.sending {
            Sending::Busy => b("Sending\u{2026}", "Sending\u{2026}", "", false),
            Sending::Done { ok: false, message, .. } => b("Not sent", "Not sent", message, true),
            Sending::Done { applied: true, message, .. } => b("Sent", "Sent", message, true),
            Sending::Done { message, .. } => b("Sent, needs a battle", "Sent", message, true),
            Sending::Idle if !open.contains(&gen) => b("Send to Battle Simulator", "Send to sim", "Battle Simulator doesn't have this generation", false),
            Sending::Idle => b(
                "Send to Battle Simulator",
                "Send to sim",
                "Put this Pokémon (level, exp, stats, moves, PP, held item) on Battle Simulator's Configure page, in the battle loaded there",
                true,
            ),
        }
    }

    /// Send `body` (a [`payload`]) without holding the window up.
    pub fn send(&self, body: Value) {
        {
            let mut s = self.shared.lock().unwrap();
            if s.sending == Sending::Busy {
                return;
            }
            s.sending = Sending::Busy;
        }
        let (shared, port, ctx) = (self.shared.clone(), self.port, self.ctx.clone());
        let spawned = std::thread::Builder::new().name("battle-sim-send".into()).spawn(move || {
            // the simulator answers within 2 s, even when it is busy
            let (ok, applied, message) = match request(port, "POST", "/pokemon", Some(&body), Duration::from_secs(5)) {
                Ok(v) => (v["ok"] == true, v["applied"] == true, v["message"].as_str().unwrap_or_default().to_string()),
                Err(e) => (false, false, format!("Battle Simulator didn't answer: {}", e)),
            };
            if ok {
                log::info!("Battle Simulator: {}", message);
            } else {
                log::error!("Battle Simulator: {}", message);
            }
            shared.lock().unwrap().sending = Sending::Done { at: Instant::now(), ok, applied, message };
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            self.shared.lock().unwrap().sending = Sending::Done { at: Instant::now(), ok: false, applied: false, message: e.to_string() };
        }
    }
}

/// The generations of the simulator listening on `port`, if it is one.
fn status(port: u16) -> Option<Vec<u8>> {
    let v = request(port, "GET", "/status", None, Duration::from_secs(1)).ok()?;
    if v["app"] != "battlesim" {
        return None;
    }
    Some(v["generations"].as_array()?.iter().filter_map(|g| g.as_u64()?.try_into().ok()).collect())
}

fn request(port: u16, method: &str, path: &str, body: Option<&Value>, timeout: Duration) -> Result<Value, String> {
    let err = |e: std::io::Error| e.to_string();
    // a closed port on Windows takes 2 s to say so without a timeout
    let mut stream = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), Duration::from_millis(300)).map_err(err)?;
    stream.set_read_timeout(Some(timeout)).map_err(err)?;
    stream.set_write_timeout(Some(timeout)).map_err(err)?;
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all((head + &body).as_bytes()).map_err(err)?;
    let mut reply = Vec::new();
    stream.take(64 * 1024).read_to_end(&mut reply).map_err(err)?;
    let reply = String::from_utf8_lossy(&reply);
    let (_, json) = reply.split_once("\r\n\r\n").ok_or("no answer")?;
    serde_json::from_str(json).map_err(|e| e.to_string())
}

/// The solo Pokémon of `state`, the state before the event called `before`, as the simulator takes
/// it. Stat arrays are HP, Attack, Defense, Speed, Sp. Atk, Sp. Def.
pub fn payload(gen: &GenData, state: &RouteState, pp: Option<&PpSnapshot>, before: &str) -> Value {
    let p = &state.solo_pkmn;
    let six = |s: &StatBlock| [s.hp, s.attack, s.defense, s.speed, s.special_attack, s.special_defense].map(|v| v.max(0));
    let moves: [&str; 4] = std::array::from_fn(|i| p.move_list.get(i).and_then(|m| m.as_deref()).unwrap_or(""));
    // PP left, for the slots the ledger has the same move in (overdrawn: none left)
    let pp_left: [Option<i64>; 4] = std::array::from_fn(|i| {
        let slot = pp?.slots[i].as_ref()?;
        (slot.move_name == moves[i]).then(|| slot.cur.clamp(0, 64))
    });
    let generation = gen.get_generation();
    json!({
        "version": gen.version_name(),
        "generation": generation,
        "before": before,
        "pokemon": {
            "species": p.species_def.name,
            "level": p.cur_level,
            "exp": p.cur_xp,
            "moves": moves,
            "pp_ups": p.pp_ups,
            "ivs": six(&p.dvs),
            // what the current stats count, and all of it (the stats catch up at a level-up)
            "evs_counted": six(&p.realized_stat_xp),
            "evs": six(&p.unrealized_stat_xp),
            "held_item": p.held_item.as_deref().filter(|i| !i.trim().is_empty()),
            "ability": p.ability,
            "nature": (generation >= 3).then(|| (p.nature.0, p.nature.display_name())),
        },
        "pp": pp_left,
    })
}
