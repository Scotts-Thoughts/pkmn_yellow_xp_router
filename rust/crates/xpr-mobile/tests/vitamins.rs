//! Battle-summary vitamin stepper: stepping a stat's count down to 0 must
//! land on 0, not jump back to the original total.

use serde_json::{json, Value};
use xpr_mobile::session::Session;

fn call(s: &mut Session, m: &str, p: Value) -> Value {
    match s.dispatch(m, &p) {
        Ok(v) => v,
        Err(e) => panic!("{} {} failed: {}", m, p, e),
    }
}

fn scratch() -> (std::path::PathBuf, std::path::PathBuf) {
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/xpr-mobile-vitamins").join(format!("{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let cfg = base.join("cfg");
    let data = base.join("data");
    std::fs::create_dir_all(data.join("saved_routes")).unwrap();
    (cfg, data)
}

fn count(v: &Value, stat: &str) -> i64 {
    v["vitamins"].as_array().unwrap().iter().find(|r| r["stat"] == stat).unwrap()["count"].as_i64().unwrap()
}

fn vit(s: &mut Session, tid: i64, stat: &str, delta: i64) -> i64 {
    call(s, "battle.action", json!({"op": "vitamin", "stat": stat, "delta": delta}));
    let _ = tid;
    count(&call(s, "battle.view", json!({})), stat)
}

fn setup() -> (Session, i64, i64, String) {
    let (cfg, data) = scratch();
    let mut s = Session::new(cfg, data).unwrap();
    call(&mut s, "newroute.create", json!({"version": "Yellow", "species": "Pikachu", "base": "Empty Route", "dvs": {"attack": 15, "defense": 15, "special_attack": 15, "speed": 15}, "nature": 0, "ability_idx": 0, "name": "vitamins"}));
    let tid = call(&mut s, "event.create", json!({"draft": {"kind": "trainer", "trainer": "Rival1 1"}}))["id"].as_i64().unwrap();
    let other = call(&mut s, "event.create", json!({"after": tid, "draft": {"kind": "trainer", "trainer": "Brock 1"}}))["id"].as_i64().unwrap();
    let b = call(&mut s, "battle.load", json!({"id": tid}));
    let stat = b["vitamins"].as_array().unwrap().iter().find(|r| r["label"].as_str().unwrap().to_lowercase().contains("sp")).unwrap()["stat"].as_str().unwrap().to_string();
    (s, tid, other, stat)
}

/// Reopen the battle so the next click shadows the existing vitamin event,
/// the way it does when you come back to a battle later.
fn reopen(s: &mut Session, tid: i64, other: i64) {
    call(s, "battle.load", json!({"id": other}));
    call(s, "battle.load", json!({"id": tid}));
}

#[test]
fn step_down_to_zero() {
    let (mut s, tid, other, stat) = setup();
    assert_eq!(vit(&mut s, tid, &stat, 6), 6);
    reopen(&mut s, tid, other);
    for want in (0..6).rev() {
        assert_eq!(vit(&mut s, tid, &stat, -1), want, "stepping down to {}", want);
    }
    // and back up again from 0
    assert_eq!(vit(&mut s, tid, &stat, 1), 1);
    assert_eq!(vit(&mut s, tid, &stat, 1), 2);
    assert_eq!(vit(&mut s, tid, &stat, -2), 0);
}

#[test]
fn burst_removes_across_events() {
    let (mut s, tid, other, stat) = setup();
    assert_eq!(vit(&mut s, tid, &stat, 3), 3);
    reopen(&mut s, tid, other);
    assert_eq!(vit(&mut s, tid, &stat, 3), 6);
    reopen(&mut s, tid, other);
    // one debounced burst of six clicks
    assert_eq!(vit(&mut s, tid, &stat, -6), 0);
}
