//! Plausibility checks run by the client before upload and again by the server on receipt.
//! They reject malformed or obviously fabricated bundles; they can't prove a bundle is genuine.

use std::collections::{HashMap, HashSet};

use crate::Bundle;

const MAX_COORD: f32 = 30_000.0; // world units; maps fit in about +-15k
const MAX_SPEED: f32 = 12_000.0; // units/s; sprinting is ~675; falling off a map (Abyss) passes 5,000
const MAX_TEXT: usize = 96;

#[derive(Debug, thiserror::Error, PartialEq)]
#[error("bundle check failed: {0}")]
pub struct CheckError(pub String);

fn fail<T>(msg: impl Into<String>) -> Result<T, CheckError> {
    Err(CheckError(msg.into()))
}

/// Text columns may only hold game identifiers: no spaces beyond single ones, no free text.
fn ident_ok(s: &str) -> bool {
    s.len() <= MAX_TEXT
        && s.chars().all(|c| c.is_ascii_alphanumeric() || " _-./:".contains(c))
}

fn coord_ok(v: f32) -> bool {
    v.is_finite() && v.abs() <= MAX_COORD
}

pub fn check(b: &Bundle) -> Result<(), CheckError> {
    let m = &b.manifest;
    let n = b.players.len();
    if n != 10 {
        return fail(format!("{n} players (only 5v5 modes are accepted)"));
    }
    for s in [&m.game_build, &m.map, &m.mode, &m.queue, &m.parser, &m.client_version] {
        if !ident_ok(s) {
            return fail(format!("manifest text not allowed: {s:?}"));
        }
    }
    let mut pids = HashSet::new();
    for p in &b.players {
        if p.pid.len() != 16 || !p.pid.chars().all(|c| c.is_ascii_hexdigit()) || !pids.insert(&p.pid) {
            return fail("player ids must be 16 unique hex digits");
        }
        if p.team != "red" && p.team != "blue" {
            return fail(format!("team {:?}", p.team));
        }
        if !ident_ok(&p.agent) || p.rank_tier.is_some_and(|t| !(0..=40).contains(&t)) {
            return fail("player row out of range");
        }
    }

    let nr = b.rounds.len();
    if nr == 0 || nr > 60 || m.rounds as usize != nr {
        return fail(format!("{nr} rounds (manifest says {})", m.rounds));
    }
    for (i, r) in b.rounds.iter().enumerate() {
        if r.round as usize != i {
            return fail("rounds must be numbered 0..n in order");
        }
        for s in [&r.winner_team, &r.winner_role, &r.result, &r.red_role].into_iter().flatten() {
            if !ident_ok(s) {
                return fail(format!("round text not allowed: {s:?}"));
            }
        }
    }

    let p_ok = |p: u8| (p as usize) < n;
    let r_ok = |r: u16| (r as usize) < nr;
    if b.movement.len() < 1_000 {
        return fail("almost no movement");
    }
    for mv in &b.movement {
        if !p_ok(mv.p) || !r_ok(mv.round) {
            return fail("movement row refers to an unknown player or round");
        }
        if ![mv.x, mv.y, mv.z].into_iter().all(coord_ok) || !mv.yaw.is_finite() || !mv.pitch.is_finite() {
            return fail("movement position out of bounds");
        }
        let speed = (mv.vx * mv.vx + mv.vy * mv.vy + mv.vz * mv.vz).sqrt();
        if !speed.is_finite() || speed > MAX_SPEED {
            return fail(format!("movement speed {speed}"));
        }
    }

    let mut deaths: HashMap<(u16, u8), u32> = HashMap::new();
    for k in &b.kills {
        if !p_ok(k.victim) || k.killer.is_some_and(|p| !p_ok(p)) || !r_ok(k.round) || !ident_ok(&k.weapon) {
            return fail("kill row out of range");
        }
        let pos = [k.killer_x, k.killer_y, k.killer_z, k.victim_x, k.victim_y, k.victim_z];
        if !pos.into_iter().flatten().all(coord_ok) {
            return fail("kill position out of bounds");
        }
        let d = deaths.entry((k.round, k.victim)).or_default();
        *d += 1;
        if *d > 3 {
            return fail("a player died more than 3 times in one round");
        }
    }
    for d in &b.damage {
        if !p_ok(d.victim) || d.attacker.is_some_and(|p| !p_ok(p)) || !r_ok(d.round) {
            return fail("damage row out of range");
        }
        if !d.damage.is_finite() || !(0.0..=1_000.0).contains(&d.damage) || !ident_ok(&d.bone) || !ident_ok(&d.weapon) {
            return fail("damage value out of range");
        }
    }
    let mut cast_ids = HashSet::new();
    for c in &b.casts {
        if !p_ok(c.p) || !r_ok(c.round) || ![c.x, c.y, c.z].into_iter().all(coord_ok) || !cast_ids.insert(c.id) {
            return fail("cast row out of range");
        }
    }
    for e in &b.cast_effects {
        if !cast_ids.contains(&e.cast_id) || ![e.x, e.y, e.z].into_iter().all(coord_ok) {
            return fail("cast effect out of range");
        }
    }
    for e in &b.equips {
        if !p_ok(e.p) || !r_ok(e.round) || !ident_ok(&e.item) {
            return fail("equip row out of range");
        }
    }
    for e in &b.economy {
        let money = [e.money_start, e.money_buy_end];
        if !p_ok(e.p) || !r_ok(e.round) || money.into_iter().flatten().any(|v| !(0..=20_000).contains(&v)) {
            return fail("economy row out of range");
        }
    }
    for s in &b.spike {
        if !r_ok(s.round) || !["planted", "defused", "exploded"].contains(&s.event.as_str()) {
            return fail("spike row out of range");
        }
    }
    Ok(())
}
