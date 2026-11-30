//! One vrfkit pass over a replay, collecting just what the match model needs.
//!
//! Field names and joins were worked out on real 13.06 and 13.10 replays (DESIGN.md §6):
//! - players: `BombPlayerState` actors carry `Subject`, `AssignedTeamState`, `CompetitiveTier`
//!   and `SpawnedCharacter`; a team state's `TeamComponent` points at `RedTeam` / `BlueTeam`.
//! - rounds: `MulticastSetPhase.NewPhase` (2 reset, 3 buy start, 4 buy end, 5 post-round) and
//!   `RoundResults[i].*` on the game state.
//! - kills and damage: `MulticastNotifyDamage_{Point,Base}` RPCs on the victim's character.
//! - casts: `AbilityCastsThisRound[i].*` delta snapshots; `EffectLocations` is an untyped array
//!   decoded here from its raw bytes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::convert::Infallible;
use std::path::Path;

use vrf_share_bundle as b;
use vrfkit::gameplay::{GameplayKind, native_event};
use vrfkit::{FieldRecord, ReplayEvent, ReplayReader};

use crate::{Match, MatchPlayer, ParseError, names};

#[derive(Default)]
struct PlayerState {
    subject: Option<String>,
    team_state: Option<u32>,
    rank_tier: Option<i32>,
    characters: Vec<u32>,
}

#[derive(Default, Clone)]
struct DamageRpc {
    t: u32,
    taken: Option<f64>,
    killed: Option<bool>,
    damager_ps: Option<u32>,
    credit_ps: Option<u32>,
    character: Option<u32>,
    damage_type: Option<u32>,
    origin: Option<[f32; 3]>,
    bone: Option<String>,
    wall: Option<bool>,
    seen: u64, // bit set of leaves already filled: a repeat starts a new RPC
}

#[derive(Default, Clone)]
struct CastState {
    player: Option<String>,
    slot: Option<u8>,
    round: Option<u16>,
    phase: Option<u8>,
    cast_time: Option<f64>,
    loc: Option<[f32; 3]>,
    effects: Vec<[f32; 3]>,
}

struct CastRow {
    player: String,
    slot: u8,
    round: u16,
    phase: u8,
    cast_time: f64,
    loc: [f32; 3],
    effects: Vec<[f32; 3]>,
}

#[derive(Default)]
struct RoundResult {
    winner: Option<String>,
    winner_role: Option<String>,
    result: Option<String>,
    team_names: BTreeMap<usize, String>,
    team_roles: BTreeMap<usize, String>,
}

#[derive(Default)]
struct State {
    level: String,
    branch: String,
    duration_ms: u32,
    loadout_agents: HashMap<String, String>,
    actor_class: HashMap<u32, String>,
    ps: BTreeMap<u32, PlayerState>,
    team_component: HashMap<u32, u32>,
    game_mode: Option<u32>,
    phases: Vec<(u32, i64)>,
    results: BTreeMap<usize, RoundResult>,
    moves: Vec<vrfkit::MovementRecord>,
    damage_open: HashMap<(u32, u32, Option<u32>, bool), DamageRpc>,
    damage: Vec<DamageRpc>,
    casts_live: HashMap<(u32, Option<u32>, usize), CastState>,
    casts: BTreeMap<(String, u16, u8, u64), CastRow>,
    money: Vec<(u32, u32, i32)>,       // (t, player state, credits)
    start_money: Vec<(u32, u32, i32)>, // (t, player state, StartOfRoundMoney)
    equips: Vec<(u32, u32, u32)>,      // (t, character, item guid)
    zones: Vec<(u32, u32, String)>,    // (t, actor, region)
    spike: Vec<(u32, &'static str)>,
}

/// UE's packed NetGUID: 7 bits per byte, low bit = "more bytes follow".
fn packed_guid(raw: &[u8]) -> Option<u32> {
    let mut v: u64 = 0;
    for (i, byte) in raw.iter().enumerate().take(5) {
        v |= u64::from(byte >> 1) << (7 * i);
        if byte & 1 == 0 {
            return u32::try_from(v).ok();
        }
    }
    None
}

fn guid_of(f: &FieldRecord) -> Option<u32> {
    match f.value_i64 {
        Some(v) => u32::try_from(v).ok(),
        None => f.raw_bits.as_deref().and_then(packed_guid),
    }
}

/// `(x,y,z)` as vrfkit prints vectors.
fn vec3(s: &str) -> Option<[f32; 3]> {
    let s = s.trim().strip_prefix('(')?.strip_suffix(')')?;
    let mut it = s.split(',').map(|p| p.trim().parse::<f64>().ok().map(|v| v as f32));
    Some([it.next()??, it.next()??, it.next()??])
}

/// `EffectLocations` raw array: [2n] then per element [handle][16 81 02][3 x f64 LE][00], then 00.
fn effect_locations(raw: &[u8]) -> Vec<[f32; 3]> {
    let mut out = Vec::new();
    let mut i = 1;
    while i + 29 <= raw.len() && raw[i] != 0 {
        if raw[i + 1..i + 4] != [0x16, 0x81, 0x02] {
            break;
        }
        let d = |o: usize| f64::from_le_bytes(raw[i + 4 + o..i + 12 + o].try_into().unwrap()) as f32;
        let p = [d(0), d(8), d(16)];
        if p.iter().all(|v| v.is_finite() && v.abs() < 30_000.0) {
            out.push(p);
        }
        i += 29;
    }
    out
}

fn last_segment(path: &str) -> &str {
    path.rsplit(['/', '.']).next().unwrap_or(path)
}

impl State {
    fn metadata(&mut self, pre: &vrfkit::Preamble) {
        let h = &pre.header;
        self.level = h.level_names_and_times.first().map(|l| l.0.clone()).unwrap_or_default();
        self.branch = h.replay_version.branch.trim_start_matches("++Ares-Core+").to_string();
        self.duration_ms = pre.info.length_in_ms.max(0) as u32;
        for s in &h.game_specific_data {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(s) else { continue };
            for pl in v.get("playerLoadouts").and_then(|x| x.as_array()).into_iter().flatten() {
                if let (Some(subj), Some(ch)) = (pl["subject"].as_str(), pl["characterId"].as_str()) {
                    if let Some(name) = names::agent_by_uuid(ch) {
                        self.loadout_agents.insert(subj.to_string(), name.to_string());
                    }
                }
            }
        }
    }

    fn field(&mut self, f: &FieldRecord) {
        let Some(name) = f.field_name.as_deref() else { return };
        let group = &*f.group_path;
        if let Some(leaf) = name.strip_prefix("MulticastNotifyDamage_Point.") {
            return self.damage_field(f, true, leaf);
        }
        if let Some(leaf) = name.strip_prefix("MulticastNotifyDamage_Base.") {
            return self.damage_field(f, false, leaf);
        }
        if let Some(rest) = name.strip_prefix("AbilityCastsThisRound[") {
            return self.cast_field(f, rest);
        }
        if let Some(rest) = name.strip_prefix("RoundResults[") {
            return self.round_result(f, rest);
        }
        match name {
            "Subject" if group.contains("PlayerState") => {
                if let Some(s) = f.value_str.as_deref() {
                    self.ps.entry(f.actor_net_guid).or_default().subject = Some(s.to_string());
                }
            }
            "AssignedTeamState" if group.contains("PlayerState") => {
                self.ps.entry(f.actor_net_guid).or_default().team_state = guid_of(f);
            }
            "CompetitiveTier" if group.contains("PlayerState") => {
                self.ps.entry(f.actor_net_guid).or_default().rank_tier = f.value_i64.map(|v| v as i32);
            }
            "SpawnedCharacter" if group.contains("PlayerState") => {
                if let Some(c) = guid_of(f).filter(|c| *c != 0) {
                    let chars = &mut self.ps.entry(f.actor_net_guid).or_default().characters;
                    if !chars.contains(&c) {
                        chars.push(c);
                    }
                }
            }
            "TeamComponent" if group.contains("TeamState") => {
                if let Some(g) = guid_of(f) {
                    self.team_component.insert(f.actor_net_guid, g);
                }
            }
            "GameModeClass" if group.contains("GameState") => self.game_mode = guid_of(f),
            "MulticastSetPhase.NewPhase" => {
                if let Some(v) = f.value_i64 {
                    self.phases.push((f.time_ms, v));
                }
            }
            "Money" if group.contains("MoneyManagement") => {
                if let Some(v) = f.value_i64 {
                    self.money.push((f.time_ms, f.actor_net_guid, v as i32));
                }
            }
            "StartOfRoundMoney" if group.contains("MoneyManagement") => {
                if let Some(v) = f.value_i64 {
                    self.start_money.push((f.time_ms, f.actor_net_guid, v as i32));
                }
            }
            "NewCurrentEquippable" if group.contains("AresInventory") => {
                if let Some(g) = guid_of(f).filter(|g| *g != 0) {
                    self.equips.push((f.time_ms, f.actor_net_guid, g));
                }
            }
            "CurrentRegion" if group.contains("CalloutRegion") => {
                if let Some(s) = f.value_str.as_deref() {
                    self.zones.push((f.time_ms, f.actor_net_guid, s.to_string()));
                }
            }
            _ => {}
        }
    }

    fn damage_field(&mut self, f: &FieldRecord, point: bool, leaf: &str) {
        const LEAVES: &[&str] = &[
            "DamageTaken", "bDamageKilledTarget", "DamagerPlayerState", "KillCreditPlayerState",
            "Character", "DamageType", "DamageOrigin", "DamagedBone", "bIsWallPenetration",
        ];
        let Some(bit) = LEAVES.iter().position(|l| *l == leaf) else { return };
        let key = (f.packet_id, f.actor_net_guid, f.object_net_guid, point);
        let open = self.damage_open.entry(key).or_insert_with(|| DamageRpc { t: f.time_ms, ..Default::default() });
        if open.seen & (1 << bit) != 0 {
            let done = std::mem::replace(open, DamageRpc { t: f.time_ms, ..Default::default() });
            self.damage.push(done);
        }
        let open = self.damage_open.get_mut(&key).expect("just inserted");
        open.seen |= 1 << bit;
        match leaf {
            "DamageTaken" => open.taken = f.value_f64,
            "bDamageKilledTarget" => open.killed = f.value_bool,
            "DamagerPlayerState" => open.damager_ps = guid_of(f),
            "KillCreditPlayerState" => open.credit_ps = guid_of(f),
            "Character" => open.character = guid_of(f),
            "DamageType" => open.damage_type = guid_of(f),
            "DamageOrigin" => open.origin = f.value_str.as_deref().and_then(vec3),
            "DamagedBone" => open.bone = f.value_str.as_deref().map(str::to_string),
            "bIsWallPenetration" => open.wall = f.value_bool,
            _ => {}
        }
    }

    fn cast_field(&mut self, f: &FieldRecord, rest: &str) {
        let Some((idx, leaf)) = rest.split_once("].") else { return };
        let Ok(idx) = idx.parse::<usize>() else { return };
        if leaf.contains('[') {
            return; // nested Effects[] arrays: not used
        }
        let leaf = leaf.split('_').next().unwrap_or(leaf);
        let c = self.casts_live.entry((f.actor_net_guid, f.object_net_guid, idx)).or_default();
        match leaf {
            "Player" => c.player = f.value_str.as_deref().map(str::to_string),
            "Slot" => c.slot = f.value_i64.map(|v| v as u8),
            "Round" => c.round = f.value_i64.map(|v| v as u16),
            "RoundPhase" => c.phase = f.value_i64.map(|v| v as u8),
            "CastTime" => c.cast_time = f.value_f64,
            "CastLocation" => c.loc = f.value_str.as_deref().and_then(vec3),
            "EffectLocations" => c.effects = f.raw_bits.as_deref().map(effect_locations).unwrap_or_default(),
            _ => return,
        }
        if let (Some(player), Some(slot), Some(round), Some(t), Some(loc)) =
            (&c.player, c.slot, c.round, c.cast_time, c.loc)
        {
            let row = CastRow {
                player: player.clone(),
                slot,
                round,
                phase: c.phase.unwrap_or(0),
                cast_time: t,
                loc,
                effects: c.effects.clone(),
            };
            self.casts.insert((player.clone(), round, slot, t.to_bits()), row);
        }
    }

    fn round_result(&mut self, f: &FieldRecord, rest: &str) {
        let Some((idx, leaf)) = rest.split_once("].") else { return };
        let Ok(idx) = idx.parse::<usize>() else { return };
        let r = self.results.entry(idx).or_default();
        let s = || f.value_str.as_deref().map(str::to_string);
        match leaf {
            "WinningTeam" => r.winner = s(),
            "WinningTeamRole" => r.winner_role = s(),
            "RoundResult" => r.result = s(),
            _ => {
                if let Some((team, tl)) = leaf.strip_prefix("TeamResults[").and_then(|x| x.split_once("].")) {
                    if let (Ok(j), Some(v)) = (team.parse::<usize>(), s()) {
                        match tl {
                            "TeamName" => drop(r.team_names.insert(j, v)),
                            "TeamRole" => drop(r.team_roles.insert(j, v)),
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    fn records(&mut self, batch: &vrfkit::ReplayRecords<'_>) {
        for a in batch.actors {
            if a.event == "open" {
                if let Some(c) = &a.class_path {
                    self.actor_class.insert(a.actor_net_guid, last_segment(c).to_string());
                }
            }
        }
        for f in batch.fields {
            self.field(f);
        }
        // A batch is one packet: every damage RPC in it is complete now.
        for (_, d) in self.damage_open.drain() {
            self.damage.push(d);
        }
        self.moves.extend_from_slice(batch.movement);
    }
}

fn round_of(starts: &[u32], t: u32) -> u16 {
    starts.partition_point(|s| *s <= t).saturating_sub(1) as u16
}

pub fn parse(path: &Path) -> Result<Match, ParseError> {
    let mut st = State::default();
    let summary = ReplayReader::new()
        .read_path(path, |event| {
            match event {
                ReplayEvent::Metadata(pre) => st.metadata(pre),
                ReplayEvent::Records(batch) => st.records(&batch),
                ReplayEvent::ContainerEvent(raw) => {
                    if let Ok(Some(ev)) = native_event(&raw) {
                        let kind = match ev.kind {
                            GameplayKind::SpikePlanted => Some("planted"),
                            GameplayKind::SpikeDefused => Some("defused"),
                            GameplayKind::SpikeExploded => Some("exploded"),
                            _ => None,
                        };
                        if let Some(k) = kind {
                            st.spike.push((ev.time_ms(), k));
                        }
                    }
                }
                _ => {}
            }
            Ok::<(), Infallible>(())
        })
        .map_err(|e| ParseError::Replay(e.to_string()))?;
    let paths: HashMap<u32, String> = summary.net_guids.into_iter().map(|g| (g.net_guid, g.path)).collect();
    build(st, &paths)
}

fn build(st: State, paths: &HashMap<u32, String>) -> Result<Match, ParseError> {
    // Players: PlayerStates with an account id, in a stable order (team, then agent).
    let mut players = Vec::new();
    let mut ps_index: HashMap<u32, u8> = HashMap::new();
    let mut char_index: HashMap<u32, u8> = HashMap::new();
    let mut staged: Vec<(MatchPlayer, u32, Vec<u32>)> = Vec::new();
    for (guid, ps) in &st.ps {
        let Some(subject) = ps.subject.clone() else { continue };
        let team = ps
            .team_state
            .and_then(|t| st.team_component.get(&t))
            .and_then(|c| paths.get(c))
            .map(|p| p.trim_end_matches("Team").to_ascii_lowercase())
            .unwrap_or_default();
        let agent = st.loadout_agents.get(&subject).cloned().or_else(|| {
            ps.characters.iter().find_map(|c| {
                let cls = st.actor_class.get(c)?;
                names::agent_by_codename(cls.split('_').next()?).map(str::to_string)
            })
        });
        let agent = agent.unwrap_or_else(|| "Unknown".into());
        staged.push((MatchPlayer { subject, team, agent, rank_tier: ps.rank_tier }, *guid, ps.characters.clone()));
    }
    staged.sort_by(|a, b| (&a.0.team, &a.0.agent, &a.0.subject).cmp(&(&b.0.team, &b.0.agent, &b.0.subject)));
    for (i, (p, guid, chars)) in staged.into_iter().enumerate() {
        ps_index.insert(guid, i as u8);
        for c in chars {
            char_index.insert(c, i as u8);
        }
        players.push(p);
    }
    if players.len() != 10 {
        return Err(ParseError::Unsupported(format!("{} players found, expected 10", players.len())));
    }

    // Rounds from the phase stream: each buy start (3) opens a round.
    let mut rounds: Vec<b::Round> = Vec::new();
    for &(t, ph) in &st.phases {
        match ph {
            3 => rounds.push(b::Round { round: rounds.len() as u16, start_ms: t, ..Default::default() }),
            4 => {
                if let Some(r) = rounds.last_mut() {
                    r.buy_end_ms.get_or_insert(t);
                }
            }
            5 => {
                if let Some(r) = rounds.last_mut() {
                    r.end_ms.get_or_insert(t);
                }
            }
            _ => {}
        }
    }
    if rounds.is_empty() {
        return Err(ParseError::Unsupported("no rounds found (not a spike-plant mode?)".into()));
    }
    for r in &mut rounds {
        if let Some(res) = st.results.get(&(r.round as usize)) {
            r.winner_team = res.winner.as_ref().map(|w| w.to_ascii_lowercase());
            r.winner_role = res.winner_role.clone();
            r.result = res.result.clone();
            r.red_role = res
                .team_names
                .iter()
                .find(|(_, n)| n.eq_ignore_ascii_case("red"))
                .and_then(|(j, _)| res.team_roles.get(j).cloned());
        }
    }
    let starts: Vec<u32> = rounds.iter().map(|r| r.start_ms).collect();

    // Movement: player characters only, sorted, unchanged samples dropped.
    let mut movement: Vec<b::Movement> = st
        .moves
        .iter()
        .filter_map(|m| {
            let p = *char_index.get(&m.character_net_guid)?;
            // Samples far outside any map are falls into the void (Abyss): not useful.
            if ![m.pos_x, m.pos_y, m.pos_z].iter().all(|v| v.is_finite() && v.abs() < 30_000.0) {
                return None;
            }
            Some(b::Movement {
                round: round_of(&starts, m.time_ms),
                t_ms: m.time_ms,
                tick: m.timestamp,
                p,
                x: m.pos_x,
                y: m.pos_y,
                z: m.pos_z,
                yaw: m.yaw,
                pitch: m.pitch,
                vx: m.vel_x,
                vy: m.vel_y,
                vz: m.vel_z,
            })
        })
        .collect();
    movement.sort_by_key(|m| (m.p, m.t_ms, m.tick));
    movement.dedup_by(|cur, prev| {
        cur.p == prev.p && (cur.x, cur.y, cur.z, cur.yaw, cur.pitch) == (prev.x, prev.y, prev.z, prev.yaw, prev.pitch)
    });
    // Per-player index for "where was p at t".
    let mut by_player: Vec<Vec<(u32, [f32; 3])>> = vec![Vec::new(); players.len()];
    for m in &movement {
        by_player[m.p as usize].push((m.t_ms, [m.x, m.y, m.z]));
    }
    let pos_at = |p: u8, t: u32| -> Option<[f32; 3]> {
        let v = &by_player[p as usize];
        let i = v.partition_point(|x| x.0 <= t);
        (i > 0).then(|| v[i - 1].1)
    };
    // One player's samples together compress about twice as well as interleaved ones.
    movement.sort_by_key(|m| (m.round, m.p, m.t_ms, m.tick));

    // Damage and kills on player characters.
    let weapon = |g: Option<u32>| g.and_then(|g| paths.get(&g)).map(|p| names::weapon_name(p)).unwrap_or_else(|| "Unknown".into());
    let mut damage = Vec::new();
    let mut kills = Vec::new();
    let mut seen_kill = HashSet::new();
    let mut dmg = st.damage;
    dmg.sort_by_key(|d| d.t);
    for d in &dmg {
        let Some(victim) = d.character.and_then(|c| char_index.get(&c).copied()) else { continue };
        let round = round_of(&starts, d.t);
        let attacker = d.damager_ps.and_then(|g| ps_index.get(&g).copied());
        let bone = d.bone.clone().unwrap_or_default();
        let headshot = bone.eq_ignore_ascii_case("head");
        let w = weapon(d.damage_type);
        damage.push(b::Damage {
            round,
            t_ms: d.t,
            attacker,
            victim,
            damage: d.taken.unwrap_or(0.0) as f32,
            bone: bone.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(64).collect(),
            weapon: w.clone(),
            killed: d.killed == Some(true),
            wallbang: d.wall == Some(true),
        });
        if d.killed == Some(true) && seen_kill.insert((victim, d.t)) {
            let killer = d.credit_ps.and_then(|g| ps_index.get(&g).copied());
            let vp = pos_at(victim, d.t);
            let in_map = |p: &[f32; 3]| p.iter().all(|v| v.is_finite() && v.abs() < 30_000.0);
            let kp = d.origin.or_else(|| killer.and_then(|k| pos_at(k, d.t))).filter(in_map);
            let vp = vp.filter(in_map);
            kills.push(b::Kill {
                round,
                t_ms: d.t,
                killer,
                victim,
                weapon: w,
                killer_x: kp.map(|p| p[0]),
                killer_y: kp.map(|p| p[1]),
                killer_z: kp.map(|p| p[2]),
                victim_x: vp.map(|p| p[0]),
                victim_y: vp.map(|p| p[1]),
                victim_z: vp.map(|p| p[2]),
                headshot,
                wallbang: d.wall == Some(true),
            });
        }
    }

    // Casts: absolute time from the phase the game says the cast happened in.
    let subject_index: HashMap<&str, u8> =
        players.iter().enumerate().map(|(i, p)| (p.subject.as_str(), i as u8)).collect();
    let mut casts = Vec::new();
    let mut cast_effects = Vec::new();
    let mut rows: Vec<&CastRow> = st.casts.values().collect();
    rows.sort_by(|a, b| a.round.cmp(&b.round).then(a.cast_time.total_cmp(&b.cast_time)));
    for c in rows {
        let Some(&p) = subject_index.get(c.player.as_str()) else { continue };
        let Some(r) = rounds.get(c.round as usize) else { continue };
        let anchor = if c.phase >= 4 { r.buy_end_ms.unwrap_or(r.start_ms) } else { r.start_ms };
        let id = casts.len() as u32;
        casts.push(b::Cast {
            id,
            round: c.round,
            t_ms: anchor + (c.cast_time.max(0.0) * 1000.0) as u32,
            p,
            slot: c.slot,
            x: c.loc[0],
            y: c.loc[1],
            z: c.loc[2],
        });
        cast_effects.extend(c.effects.iter().map(|e| b::CastEffect { cast_id: id, x: e[0], y: e[1], z: e[2] }));
    }
    casts.sort_by_key(|c| (c.t_ms, c.p));

    // Equips: item class at the time it was equipped.
    let mut equips: Vec<b::Equip> = st
        .equips
        .iter()
        .filter_map(|&(t, ch, item)| {
            let p = *char_index.get(&ch)?;
            let cls = st.actor_class.get(&item).cloned().or_else(|| paths.get(&item).map(|s| last_segment(s).to_string()))?;
            let cls = cls.strip_suffix("_C").unwrap_or(&cls).to_string();
            Some(b::Equip { round: round_of(&starts, t), t_ms: t, p, item: cls })
        })
        .collect();
    equips.sort_by_key(|e| (e.t_ms, e.p));

    // Economy per round and player.
    let mut economy = Vec::new();
    for r in &rounds {
        let buy_end = r.buy_end_ms.unwrap_or(r.start_ms + 45_000);
        for (&ps, &p) in &ps_index {
            let money_start = st
                .start_money
                .iter()
                .filter(|(t, g, _)| *g == ps && *t >= r.start_ms.saturating_sub(2_000) && *t <= buy_end)
                .last()
                .map(|x| x.2);
            let money_buy_end = st.money.iter().filter(|(t, g, _)| *g == ps && *t <= buy_end).last().map(|x| x.2);
            economy.push(b::Economy { round: r.round, p, money_start, money_buy_end });
        }
    }
    economy.sort_by_key(|e| (e.round, e.p));

    let mut spike: Vec<b::Spike> =
        st.spike.iter().map(|&(t, e)| b::Spike { round: round_of(&starts, t), t_ms: t, event: e.into() }).collect();
    spike.sort_by_key(|s| s.t_ms);

    let zones = st
        .zones
        .iter()
        .filter_map(|(t, a, z)| Some((*t, *char_index.get(a)?, z.clone())))
        .collect();

    let mode = st
        .game_mode
        .and_then(|g| paths.get(&g))
        .map(|p| {
            let s = last_segment(p);
            let s = s.strip_suffix("_C").unwrap_or(s);
            s.strip_suffix("GameMode").unwrap_or(s).to_string()
        })
        .unwrap_or_default();

    Ok(Match {
        game_build: st.branch,
        map: names::map_name(&st.level).unwrap_or(last_segment(&st.level)).to_string(),
        map_path: st.level,
        mode,
        duration_ms: st.duration_ms,
        players,
        rounds,
        movement,
        kills,
        damage,
        casts,
        cast_effects,
        equips,
        economy,
        spike,
        zones,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_packed_guids_and_vectors() {
        assert_eq!(packed_guid(&[0x84]), Some(66));
        assert_eq!(packed_guid(&[0xa0]), Some(80));
        assert_eq!(vec3("(-1728.73,199.57,376.3)"), Some([-1728.73, 199.57, 376.3]));
        assert_eq!(vec3("nope"), None);
    }

    #[test]
    fn decodes_effect_locations() {
        let raw = hex_bytes("020216810200000040d7aba3c0000000a009209bc0000000a0c6447f400000");
        let e = effect_locations(&raw);
        assert_eq!(e.len(), 1);
        assert!((e[0][0] + 2517.92).abs() < 0.01 && (e[0][2] - 500.3).abs() < 0.01);
    }

    fn hex_bytes(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }
}
