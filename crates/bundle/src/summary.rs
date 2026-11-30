//! Per-match aggregates: what the server stores for the public stats endpoint.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Bundle;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerSummary {
    pub agent: String,
    pub team: String,
    pub rank_tier: Option<i32>,
    pub kills: u32,
    pub deaths: u32,
    pub headshot_kills: u32,
    pub damage: f32,
    /// None for a draw or an unfinished match.
    pub won: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MatchSummary {
    pub map: String,
    pub mode: String,
    pub game_build: String,
    pub rounds: u32,
    pub duration_ms: u32,
    pub red_wins: u32,
    pub blue_wins: u32,
    pub attacker_round_wins: u32,
    pub defender_round_wins: u32,
    pub round_results: BTreeMap<String, u32>,
    pub kills: u32,
    pub headshot_kills: u32,
    pub weapon_kills: BTreeMap<String, u32>,
    pub casts: u32,
    pub plants: u32,
    pub defuses: u32,
    pub players: Vec<PlayerSummary>,
}

pub fn summarize(b: &Bundle) -> MatchSummary {
    let mut s = MatchSummary {
        map: b.manifest.map.clone(),
        mode: b.manifest.mode.clone(),
        game_build: b.manifest.game_build.clone(),
        rounds: b.rounds.len() as u32,
        duration_ms: b.manifest.duration_ms,
        casts: b.casts.len() as u32,
        ..Default::default()
    };
    for r in &b.rounds {
        match r.winner_team.as_deref() {
            Some("red") => s.red_wins += 1,
            Some("blue") => s.blue_wins += 1,
            _ => {}
        }
        match r.winner_role.as_deref() {
            Some("attacker") => s.attacker_round_wins += 1,
            Some("defender") => s.defender_round_wins += 1,
            _ => {}
        }
        if let Some(res) = &r.result {
            *s.round_results.entry(res.clone()).or_default() += 1;
        }
    }
    for e in &b.spike {
        match e.event.as_str() {
            "planted" => s.plants += 1,
            "defused" => s.defuses += 1,
            _ => {}
        }
    }
    let winner = match s.red_wins.cmp(&s.blue_wins) {
        std::cmp::Ordering::Greater => Some("red"),
        std::cmp::Ordering::Less => Some("blue"),
        std::cmp::Ordering::Equal => None,
    };
    s.players = b
        .players
        .iter()
        .map(|p| PlayerSummary {
            agent: p.agent.clone(),
            team: p.team.clone(),
            rank_tier: p.rank_tier,
            won: winner.map(|w| w == p.team),
            ..Default::default()
        })
        .collect();
    for k in &b.kills {
        s.kills += 1;
        *s.weapon_kills.entry(k.weapon.clone()).or_default() += 1;
        if k.headshot {
            s.headshot_kills += 1;
        }
        if let Some(p) = s.players.get_mut(k.victim as usize) {
            p.deaths += 1;
        }
        if let Some(p) = k.killer.and_then(|i| s.players.get_mut(i as usize)) {
            p.kills += 1;
            p.headshot_kills += k.headshot as u32;
        }
    }
    for d in &b.damage {
        if let Some(p) = d.attacker.and_then(|i| s.players.get_mut(i as usize)) {
            if b.players.get(d.victim as usize).map(|v| &v.team) != Some(&p.team) {
                p.damage += d.damage;
            }
        }
    }
    s
}
