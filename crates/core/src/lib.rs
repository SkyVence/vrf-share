//! Replay file -> match model -> anonymous bundle.
//!
//! [`parse`] reads a `.vrf` with vrfkit and builds a [`Match`]: the full, identified view used for
//! the player's local report. [`anonymize`] turns it into a [`Bundle`] for upload, keeping only
//! the listed tables and replacing account ids with per-game pseudonyms. [`fingerprint`] hashes
//! the replay file so each file is uploaded once.

mod extract;
pub mod names;

use std::io::Read;
use std::path::{Path, PathBuf};

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use vrf_share_bundle as bundle;

pub use bundle::Bundle;
pub use extract::parse;

/// vrfkit revision this build parses with: `vrfkit-v0.7.0` for a release tag, `vrfkit-<commit>`
/// for a commit on vrfkit's main branch, plus `-patched.<hash>` when patches/vrfkit applies
/// patches on top. Made by build.rs.
pub const PARSER: &str = concat!("vrfkit-", env!("VRF_SHARE_VRFKIT_PIN"));

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("can't read the replay: {0}")]
    Io(#[from] std::io::Error),
    #[error("vrfkit couldn't parse this replay ({0}). If the game was patched recently, update vrf-share.")]
    Replay(String),
    #[error("this replay isn't a supported match: {0}")]
    Unsupported(String),
}

/// A player as the local report sees them. `subject` is the Riot account id and never leaves
/// the computer.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchPlayer {
    pub subject: String,
    pub team: String,
    pub agent: String,
    pub rank_tier: Option<i32>,
}

/// The full match. Tables use the bundle row types; `p` indexes `players`.
#[derive(Debug, Clone, Default)]
pub struct Match {
    pub game_build: String,
    pub map: String,
    pub map_path: String,
    pub mode: String,
    pub duration_ms: u32,
    pub players: Vec<MatchPlayer>,
    pub rounds: Vec<bundle::Round>,
    pub movement: Vec<bundle::Movement>,
    pub kills: Vec<bundle::Kill>,
    pub damage: Vec<bundle::Damage>,
    pub casts: Vec<bundle::Cast>,
    pub cast_effects: Vec<bundle::CastEffect>,
    pub equips: Vec<bundle::Equip>,
    pub economy: Vec<bundle::Economy>,
    pub spike: Vec<bundle::Spike>,
    /// Map-zone names per player over time (local report only, not uploaded).
    pub zones: Vec<(u32, u8, String)>,
}

/// Which kind of match a replay is. The replay has no queue field (checked on 13.06 and 13.10), so
/// this is inferred:
/// - any game mode other than the standard spike mode (`Bomb`) is `OtherMode`: Swiftplay, Spike
///   Rush, Deathmatch, Escalation, Team Deathmatch, …;
/// - a standard match that ended by one round after 12–12 is `Unrated` (competitive overtime
///   needs a two-round lead; unrated ends with sudden death);
/// - a standard match where fewer than 6 of 10 players have a rank tier is `Unrated` (custom
///   games, unrated lobbies of unranked players).
///
/// Not verified yet: whether unrated replays carry the players' real rank tiers. If they do, an
/// unrated match that ends 13–x is classified `Competitive`. Premier is classified `Competitive`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queue {
    Competitive,
    Unrated,
    OtherMode,
}

impl Queue {
    pub fn as_str(self) -> &'static str {
        match self {
            Queue::Competitive => "competitive",
            Queue::Unrated => "unrated",
            Queue::OtherMode => "other",
        }
    }
}

/// Rank tiers 0–2 are "unranked" / unused; real ranks start at 3 (Iron 1).
const FIRST_RANKED_TIER: i32 = 3;

pub fn classify(m: &Match) -> Queue {
    if m.mode != "Bomb" || m.players.len() != 10 {
        return Queue::OtherMode;
    }
    let ranked = m.players.iter().filter(|p| p.rank_tier.is_some_and(|t| t >= FIRST_RANKED_TIER)).count();
    if ranked < 6 {
        return Queue::Unrated;
    }
    let red = m.rounds.iter().filter(|r| r.winner_team.as_deref() == Some("red")).count();
    let blue = m.rounds.iter().filter(|r| r.winner_team.as_deref() == Some("blue")).count();
    if red + blue >= 25 && red.abs_diff(blue) == 1 {
        return Queue::Unrated;
    }
    Queue::Competitive
}

/// Build the upload bundle. The pseudonym key is drawn here and dropped on return, so nobody,
/// including the uploader, can link a pid to an account or to the same player in another bundle.
pub fn anonymize(m: &Match) -> Bundle {
    let key: [u8; 32] = rand::random();
    let pid = |subject: &str| {
        let mut mac = Hmac::<Sha256>::new_from_slice(&key).expect("any key length works");
        mac.update(subject.as_bytes());
        hex::encode(&mac.finalize().into_bytes()[..8])
    };
    Bundle {
        manifest: bundle::Manifest {
            format_version: bundle::FORMAT_VERSION,
            client_version: env!("CARGO_PKG_VERSION").into(),
            parser: PARSER.into(),
            game_build: m.game_build.clone(),
            map: m.map.clone(),
            mode: m.mode.clone(),
            queue: classify(m).as_str().into(),
            rounds: m.rounds.len() as u32,
            duration_ms: m.duration_ms,
        },
        players: m
            .players
            .iter()
            .map(|p| bundle::Player {
                pid: pid(&p.subject),
                team: p.team.clone(),
                agent: p.agent.clone(),
                rank_tier: p.rank_tier,
            })
            .collect(),
        rounds: m.rounds.clone(),
        movement: m.movement.clone(),
        kills: m.kills.clone(),
        damage: m.damage.clone(),
        casts: m.casts.clone(),
        cast_effects: m.cast_effects.clone(),
        equips: m.equips.clone(),
        economy: m.economy.clone(),
        spike: m.spike.clone(),
    }
}

/// SHA-256 of the replay file, hex. Identifies the file, not the match or the players.
pub fn fingerprint(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Where the game keeps downloaded replays on Windows.
pub fn default_replay_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("VALORANT").join("Saved").join("Demos"))
}

/// `.vrf` files in a folder, newest first.
pub fn find_replays(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vrf")))
        .map(|p| (p.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
        .collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.0));
    Ok(v.into_iter().map(|x| x.1).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_names_the_vrfkit_pin() {
        let pin = PARSER.strip_prefix("vrfkit-").expect(PARSER);
        let pin = match pin.split_once("-patched.") {
            Some((pin, hash)) => {
                assert!(hash.len() == 8 && hash.chars().all(|c| c.is_ascii_hexdigit()), "{PARSER}");
                pin
            }
            None => pin,
        };
        let tag = pin.strip_prefix('v').is_some_and(|v| v.split('.').all(|p| p.parse::<u32>().is_ok()));
        let commit = pin.len() == 12 && pin.chars().all(|c| c.is_ascii_hexdigit());
        assert!(tag || commit, "{PARSER}");
    }

    fn with_rounds(m: &mut Match, red: usize, blue: usize) {
        m.rounds = (0..red + blue)
            .map(|i| bundle::Round {
                round: i as u16,
                winner_team: Some(if i < red { "red" } else { "blue" }.into()),
                ..Default::default()
            })
            .collect();
    }

    #[test]
    fn queue_rules() {
        let mut m = tiny();
        m.mode = "Bomb".into();
        with_rounds(&mut m, 13, 7);
        assert_eq!(classify(&m), Queue::Competitive);
        with_rounds(&mut m, 14, 12);
        assert_eq!(classify(&m), Queue::Competitive, "competitive overtime: win by two");
        with_rounds(&mut m, 13, 12);
        assert_eq!(classify(&m), Queue::Unrated, "sudden death");
        with_rounds(&mut m, 13, 7);
        for p in &mut m.players[..5] {
            p.rank_tier = Some(0);
        }
        assert_eq!(classify(&m), Queue::Unrated, "mostly unranked players");
        m.mode = "Swiftplay".into();
        assert_eq!(classify(&m), Queue::OtherMode);
    }

    fn tiny() -> Match {
        Match {
            players: (0..10)
                .map(|i| MatchPlayer {
                    subject: format!("00000000-0000-0000-0000-00000000000{i}"),
                    team: if i < 5 { "red".into() } else { "blue".into() },
                    agent: "Jett".into(),
                    rank_tier: Some(12),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn pids_differ_between_bundles_and_hide_the_account() {
        let m = tiny();
        let a = anonymize(&m);
        let b = anonymize(&m);
        assert_eq!(a.players.len(), 10);
        let pa: Vec<_> = a.players.iter().map(|p| &p.pid).collect();
        let pb: Vec<_> = b.players.iter().map(|p| &p.pid).collect();
        assert!(pa.iter().zip(&pb).all(|(x, y)| x != y), "same player must get a new pid per bundle");
        let unique: std::collections::HashSet<_> = pa.iter().collect();
        assert_eq!(unique.len(), 10);
        let text = format!("{a:?}");
        assert!(!text.contains("00000000-0000"), "account ids must not reach the bundle");
    }
}
