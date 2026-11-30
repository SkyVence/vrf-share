//! Client logic shared by the `vrf-share` CLI and the tray app: local state, sharing, reports,
//! and self-update from GitHub releases. Nothing here prompts the user; callers do that.

pub mod api;
pub mod state;
pub mod update;

use std::path::{Path, PathBuf};

use anyhow::Result;
use vrf_share_core as core;

pub use state::State;

/// Write the HTML report for a replay into the state folder and return its path.
pub fn write_report(replay: &Path, m: &core::Match, me: Option<usize>, out: Option<PathBuf>) -> Result<PathBuf> {
    let html = vrf_share_report::render(m, me);
    let out = match out {
        Some(o) => o,
        None => {
            let stem = replay.file_stem().unwrap_or_default().to_string_lossy();
            State::dir().join("reports").join(format!("report-{}.html", &stem[..stem.len().min(8)]))
        }
    };
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&out, html)?;
    Ok(out)
}

/// The player index of "me" in this match, from the account id remembered locally.
pub fn remembered_me(m: &core::Match, st: &State) -> Option<usize> {
    let me = st.me.as_ref()?;
    m.players.iter().position(|p| &p.subject == me)
}

pub const PRIVACY: &str = "\
What vrf-share reads
  Only .vrf replay files you downloaded. It never reads the game's memory or network traffic and
  doesn't need the game to be running.

Reports
  Made on your computer from the full replay. Nothing in a report is sent anywhere.
  The player you say you were is remembered in a local file, so you aren't asked again.

Shared bundles (opt-in)
  Only competitive matches are shared; other queues and modes are skipped.
  Sent:      map, game mode, game build, round results, positions and view angles of the 10
             players over time, kills, damage, ability casts and where they landed, items
             equipped, credits per round, spike events, each player's agent, team and rank tier.
  Players:   each player gets a random id that is different in every bundle, so nobody can
             link a player across matches or back to an account. Not even you.
  Never sent: account ids, Riot names, the match id (the replay file name is the match id and is
             never sent), dates, chat, skins, sprays, cards, crosshairs, party information.
  Duplicates: a SHA-256 of the replay file is sent so the same file isn't stored twice.
  Use:       training models of how players move and fight. Bundles are never published.
             Aggregate statistics (matches, rounds, agent pick rates, kills) are public.
  Delete:    `vrf-share forget` (or the tray menu) deletes everything this computer has shared.

`vrf-share export <replay> -o <folder>` writes the exact bundle so you can check it first.";
