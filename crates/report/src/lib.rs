//! The local match report: one self-contained HTML file with no network requests.
//!
//! All numbers are computed here from the match model; the page only draws them. Account ids
//! are never written into the page (players are labelled by agent and team).

use std::collections::BTreeMap;

use serde::Serialize;
use vrf_share_core::{Match, names};

const TEMPLATE: &str = include_str!("template.html");

/// Report samples per second of movement (the model has 128; the page needs far fewer).
const PATH_HZ: u32 = 4;

#[derive(Serialize)]
struct Payload<'a> {
    map: &'a str,
    mode: &'a str,
    build: &'a str,
    duration_ms: u32,
    me: Option<usize>,
    /// Minimap transform from valorant-api (x mult, x add, y mult, y add), if the map is known.
    xf: Option<[f64; 4]>,
    players: Vec<PlayerRow>,
    rounds: Vec<RoundRow>,
    /// Per round, per player: [x, y, ...] path at PATH_HZ.
    paths: Vec<Vec<Vec<f32>>>,
    kills: Vec<KillRow>,
    casts: Vec<CastRow>,
    money: Vec<Vec<Option<i32>>>,
}

#[derive(Serialize)]
struct PlayerRow {
    agent: String,
    team: String,
    /// "Ascendant 2"; None when the replay has no rank (unrated, customs, …).
    rank: Option<String>,
    kills: u32,
    deaths: u32,
    assists_dmg: u32,
    damage: u32,
    hs: u32,
    first_kills: u32,
    first_deaths: u32,
    casts: u32,
}

#[derive(Serialize)]
struct RoundRow {
    winner: Option<String>,
    winner_role: Option<String>,
    result: Option<String>,
    red_role: Option<String>,
    dur_s: u32,
    plant: bool,
}

#[derive(Serialize)]
struct KillRow {
    r: u16,
    t: f32, // seconds since buy end
    k: Option<u8>,
    v: u8,
    w: String,
    hs: bool,
    kp: Option<[f32; 2]>,
    vp: Option<[f32; 2]>,
    dist_m: Option<f32>,
}

#[derive(Serialize)]
struct CastRow {
    r: u16,
    p: u8,
    key: &'static str,
    at: [f32; 2],
    fx: Vec<[f32; 2]>,
}

fn slot_key(slot: u8) -> &'static str {
    // Measured against equipped ability classes on real replays: 3 = C, 4 = Q, 5 = E.
    // 9 is most likely the ultimate (not confirmed yet).
    match slot {
        3 => "C",
        4 => "Q",
        5 => "E",
        9 => "X",
        _ => "?",
    }
}

pub fn render(m: &Match, me: Option<usize>) -> String {
    let n = m.players.len();
    let mut players: Vec<PlayerRow> = m
        .players
        .iter()
        .map(|p| PlayerRow {
            agent: p.agent.clone(),
            team: p.team.clone(),
            rank: p.rank_tier.map(names::rank_name),
            kills: 0,
            deaths: 0,
            assists_dmg: 0,
            damage: 0,
            hs: 0,
            first_kills: 0,
            first_deaths: 0,
            casts: 0,
        })
        .collect();

    let mut first_seen = std::collections::HashSet::new();
    for k in &m.kills {
        players[k.victim as usize].deaths += 1;
        if let Some(kr) = k.killer {
            players[kr as usize].kills += 1;
            players[kr as usize].hs += k.headshot as u32;
        }
        if first_seen.insert(k.round) {
            players[k.victim as usize].first_deaths += 1;
            if let Some(kr) = k.killer {
                players[kr as usize].first_kills += 1;
            }
        }
    }
    // Damage to enemies; "assist damage" = damage to someone a teammate then killed.
    let mut dealt: BTreeMap<(u16, u8, u8), f32> = BTreeMap::new();
    for d in &m.damage {
        let Some(a) = d.attacker else { continue };
        if m.players[a as usize].team == m.players[d.victim as usize].team {
            continue;
        }
        players[a as usize].damage += d.damage.round() as u32;
        *dealt.entry((d.round, a, d.victim)).or_default() += d.damage;
    }
    for k in &m.kills {
        for (&(r, a, v), &dmg) in dealt.range((k.round, 0, 0)..(k.round + 1, 0, 0)) {
            if r == k.round && v == k.victim && Some(a) != k.killer && dmg >= 50.0 {
                players[a as usize].assists_dmg += 1;
            }
        }
    }
    for c in &m.casts {
        players[c.p as usize].casts += 1;
    }

    let plants: std::collections::HashSet<u16> =
        m.spike.iter().filter(|s| s.event == "planted").map(|s| s.round).collect();
    let rounds: Vec<RoundRow> = m
        .rounds
        .iter()
        .map(|r| RoundRow {
            winner: r.winner_team.clone(),
            winner_role: r.winner_role.clone(),
            result: r.result.clone(),
            red_role: r.red_role.clone(),
            dur_s: r.end_ms.zip(r.buy_end_ms).map(|(e, b)| e.saturating_sub(b) / 1000).unwrap_or(0),
            plant: plants.contains(&r.round),
        })
        .collect();

    // Paths: last sample per player per 1/PATH_HZ s bucket, from buy end to round end.
    let mut paths = vec![vec![Vec::<f32>::new(); n]; m.rounds.len()];
    let mut last_bucket = vec![vec![u32::MAX; n]; m.rounds.len()];
    for mv in &m.movement {
        let r = &m.rounds[mv.round as usize];
        let from = r.buy_end_ms.unwrap_or(r.start_ms).saturating_sub(5_000);
        if mv.t_ms < from || r.end_ms.is_some_and(|e| mv.t_ms > e + 3_000) {
            continue;
        }
        let bucket = mv.t_ms / (1000 / PATH_HZ);
        let lb = &mut last_bucket[mv.round as usize][mv.p as usize];
        if *lb == bucket {
            continue;
        }
        *lb = bucket;
        let path = &mut paths[mv.round as usize][mv.p as usize];
        path.push((mv.x * 0.1).round() * 10.0);
        path.push((mv.y * 0.1).round() * 10.0);
    }

    let buy_end = |r: u16| {
        let r = &m.rounds[r as usize];
        r.buy_end_ms.unwrap_or(r.start_ms)
    };
    let kills = m
        .kills
        .iter()
        .map(|k| {
            let kp = k.killer_x.zip(k.killer_y).map(|(x, y)| [x, y]);
            let vp = k.victim_x.zip(k.victim_y).map(|(x, y)| [x, y]);
            let dist_m = match (k.killer_x.zip(k.killer_y).zip(k.killer_z), k.victim_x.zip(k.victim_y).zip(k.victim_z)) {
                (Some(((a, b), c)), Some(((x, y), z))) => Some(((a - x).powi(2) + (b - y).powi(2) + (c - z).powi(2)).sqrt() / 100.0),
                _ => None,
            };
            KillRow {
                r: k.round,
                t: (k.t_ms as f32 - buy_end(k.round) as f32) / 1000.0,
                k: k.killer,
                v: k.victim,
                w: k.weapon.clone(),
                hs: k.headshot,
                kp,
                vp,
                dist_m,
            }
        })
        .collect();

    let mut fx: BTreeMap<u32, Vec<[f32; 2]>> = BTreeMap::new();
    for e in &m.cast_effects {
        fx.entry(e.cast_id).or_default().push([e.x, e.y]);
    }
    let casts = m
        .casts
        .iter()
        .map(|c| CastRow { r: c.round, p: c.p, key: slot_key(c.slot), at: [c.x, c.y], fx: fx.remove(&c.id).unwrap_or_default() })
        .collect();

    let mut money = vec![vec![None; n]; m.rounds.len()];
    for e in &m.economy {
        money[e.round as usize][e.p as usize] = e.money_start;
    }

    let xf = names::MAPS.iter().find(|x| x.0 == m.map_path).map(|x| [x.2, x.3, x.4, x.5]);
    let payload = Payload {
        map: &m.map,
        mode: &m.mode,
        build: &m.game_build,
        duration_ms: m.duration_ms,
        me,
        xf,
        players,
        rounds,
        paths,
        kills,
        casts,
        money,
    };
    // `</` can't appear inside the JSON script block.
    let json = serde_json::to_string(&payload).expect("plain data").replace("</", "<\\/");
    TEMPLATE.replace("__TITLE__", &html_escape(&format!("{} match report", m.map))).replace("__DATA__", &json)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
