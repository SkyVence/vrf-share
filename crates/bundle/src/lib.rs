//! The anonymous bundle that vrf-share uploads (DESIGN.md §3).
//!
//! A bundle is an uncompressed tar of `manifest.json` plus one zstd Parquet file per table. Every
//! table refers to players by `p`, the row index in `players.parquet`. Player ids (`pid`) are
//! per-game pseudonyms: a bundle carries no account id, name, match id or date.
//!
//! This crate has no replay parser in it, so the server can depend on it alone.

mod check;
mod io;
mod summary;

pub use check::{CheckError, check};
pub use io::{BundleError, from_tar, to_tar};
pub use summary::{MatchSummary, PlayerSummary, summarize};

use serde::{Deserialize, Serialize};

/// Bump on any change to a table or column. The server refuses versions it doesn't know.
pub const FORMAT_VERSION: u32 = 1;

/// The tables, in the order they are written to the tar.
pub const TABLES: &[&str] = &[
    "players", "rounds", "movement", "kills", "damage", "casts", "cast_effects", "equips",
    "economy", "spike",
];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bundle {
    pub manifest: Manifest,
    pub players: Vec<Player>,
    pub rounds: Vec<Round>,
    pub movement: Vec<Movement>,
    pub kills: Vec<Kill>,
    pub damage: Vec<Damage>,
    pub casts: Vec<Cast>,
    pub cast_effects: Vec<CastEffect>,
    pub equips: Vec<Equip>,
    pub economy: Vec<Economy>,
    pub spike: Vec<Spike>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format_version: u32,
    pub client_version: String,
    /// vrfkit release the client parsed with, e.g. `v0.7.0`.
    pub parser: String,
    /// Game branch, e.g. `release-13.10`.
    pub game_build: String,
    pub map: String,
    /// Game mode class, e.g. `Bomb` or `Swiftplay` (empty when unknown).
    pub mode: String,
    /// `competitive`, `unrated` or `other` (see `vrf_share_core::classify`).
    pub queue: String,
    pub rounds: u32,
    pub duration_ms: u32,
}

/// One row per player. `team` is `red` or `blue`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Player {
    /// HMAC-SHA256 of the account id under a random key that exists only while the bundle is
    /// built (16 hex digits). The same person gets a different pid in every bundle.
    pub pid: String,
    pub team: String,
    pub agent: String,
    /// The in-game competitive tier number (0 = unranked); None when the replay has none.
    pub rank_tier: Option<i32>,
}

/// Times are milliseconds since the replay started. A round runs from the start of its buy
/// phase to the start of the next one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Round {
    pub round: u16,
    pub start_ms: u32,
    pub buy_end_ms: Option<u32>,
    pub end_ms: Option<u32>,
    pub winner_team: Option<String>,
    /// `attacker` or `defender`.
    pub winner_role: Option<String>,
    /// e.g. `elimination`, `bomb detonated`, `bomb defused`, `round timer expired`.
    pub result: Option<String>,
    /// Which side red played this round.
    pub red_role: Option<String>,
}

/// One server movement sample (vrfkit's 128 Hz tick), unchanged samples dropped. Sorted by
/// round, player, time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Movement {
    pub round: u16,
    pub t_ms: u32,
    pub tick: u32,
    pub p: u8,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kill {
    pub round: u16,
    pub t_ms: u32,
    /// None for deaths with no credited player (fall damage, spike).
    pub killer: Option<u8>,
    pub victim: u8,
    pub weapon: String,
    pub killer_x: Option<f32>,
    pub killer_y: Option<f32>,
    pub killer_z: Option<f32>,
    pub victim_x: Option<f32>,
    pub victim_y: Option<f32>,
    pub victim_z: Option<f32>,
    pub headshot: bool,
    pub wallbang: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Damage {
    pub round: u16,
    pub t_ms: u32,
    pub attacker: Option<u8>,
    pub victim: u8,
    pub damage: f32,
    pub bone: String,
    pub weapon: String,
    pub killed: bool,
    pub wallbang: bool,
}

/// One ability cast. `slot` is the game's ability slot number (3, 4, 5, 9 seen so far; 9 is
/// the ultimate). `t_ms` is estimated from the round phase and the cast time the game records.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cast {
    pub id: u32,
    pub round: u16,
    pub t_ms: u32,
    pub p: u8,
    pub slot: u8,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Where a cast took effect (landing point, smoke centre, …). A cast can have several.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CastEffect {
    pub cast_id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// The item a player switched to (weapon, ability, spike), by its game class name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Equip {
    pub round: u16,
    pub t_ms: u32,
    pub p: u8,
    pub item: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Economy {
    pub round: u16,
    pub p: u8,
    pub money_start: Option<i32>,
    pub money_buy_end: Option<i32>,
}

/// Spike events: `planted`, `defused`, `exploded`. The replay doesn't say who planted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Spike {
    pub round: u16,
    pub t_ms: u32,
    pub event: String,
}
