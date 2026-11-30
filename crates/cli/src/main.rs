//! `vrf-share`: match reports from your VALORANT replays, and opt-in anonymous data sharing.

mod state;
mod upload;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use vrf_share_core as core;

use state::State;

#[derive(Parser)]
#[command(name = "vrf-share", version, about, long_about = ABOUT)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

const ABOUT: &str = "Reads VALORANT replay files (.vrf) you have downloaded. It never touches the game, \
its memory or its network traffic.\n\n`report` builds a match report on your computer. `upload` (opt-in) \
sends an anonymous copy of the gameplay data to train position models: no names, account ids, \
match id or dates. Run `vrf-share privacy` for the full list.";

#[derive(Subcommand)]
enum Cmd {
    /// List replays in the replay folder.
    Scan {
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Build an HTML report for a replay (default: the newest) and open it.
    Report {
        replay: Option<PathBuf>,
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Your agent in that match, if you don't want to be asked.
        #[arg(long)]
        me: Option<String>,
        /// Where to write the report (default: next to the replay folder's state).
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Don't open the report in the browser.
        #[arg(long)]
        no_open: bool,
    },
    /// Write the exact bundle `upload` would send, to look at before sharing.
    Export {
        replay: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Share anonymous bundles (official release builds only).
    Upload {
        replay: Option<PathBuf>,
        /// Every replay in the folder that hasn't been shared yet.
        #[arg(long)]
        all: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Accept the consent text without the prompt.
        #[arg(long)]
        yes: bool,
    },
    /// What has been shared from this computer.
    Status,
    /// Delete everything this computer has shared, on the server.
    Forget {
        #[arg(long)]
        yes: bool,
    },
    /// Exactly what is collected and what is not.
    Privacy,
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn replay_dir(dir: Option<PathBuf>) -> Result<PathBuf> {
    dir.or_else(core::default_replay_dir)
        .context("no replay folder found: pass --dir <folder with .vrf files>")
}

fn newest(dir: Option<PathBuf>) -> Result<PathBuf> {
    let d = replay_dir(dir)?;
    core::find_replays(&d)
        .with_context(|| format!("can't list {}", d.display()))?
        .into_iter()
        .next()
        .with_context(|| format!("no .vrf replays in {}", d.display()))
}

fn run(cli: Cli) -> Result<()> {
    match cli.cmd {
        Cmd::Scan { dir } => scan(&replay_dir(dir)?),
        Cmd::Report { replay, dir, me, out, no_open } => {
            let path = match replay {
                Some(p) => p,
                None => newest(dir)?,
            };
            report(&path, me, out, !no_open)
        }
        Cmd::Export { replay, out } => export(&replay, &out),
        Cmd::Upload { replay, all, dir, yes } => {
            let files = match (replay, all) {
                (Some(p), _) => vec![p],
                (None, true) => core::find_replays(&replay_dir(dir)?)?,
                (None, false) => vec![newest(dir)?],
            };
            upload::upload(&files, yes)
        }
        Cmd::Status => status(),
        Cmd::Forget { yes } => upload::forget(yes),
        Cmd::Privacy => {
            println!("{PRIVACY}");
            Ok(())
        }
    }
}

fn scan(dir: &Path) -> Result<()> {
    let st = State::load();
    let files = core::find_replays(dir).with_context(|| format!("can't list {}", dir.display()))?;
    if files.is_empty() {
        println!("No replays in {}. Download one from your match history in the game.", dir.display());
        return Ok(());
    }
    println!("{} replays in {}\n", files.len(), dir.display());
    for f in files {
        let shared = core::fingerprint(&f).ok().and_then(|fp| st.uploaded.get(&fp).cloned());
        let size = f.metadata().map(|m| m.len() / 1_000_000).unwrap_or(0);
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        let status = shared.map(|s| format!("shared ({s})")).unwrap_or_else(|| "not shared".into());
        println!("  {name:<44} {size:>4} MB  {status}");
    }
    Ok(())
}

fn parse(path: &Path) -> Result<core::Match> {
    eprintln!("Reading {} …", path.display());
    let m = core::parse(path)?;
    eprintln!(
        "  {} · {} rounds · {} kills · {} casts · {} movement samples",
        m.map,
        m.rounds.len(),
        m.kills.len(),
        m.casts.len(),
        m.movement.len()
    );
    Ok(m)
}

fn export(path: &Path, out: &Path) -> Result<()> {
    let m = parse(path)?;
    let b = core::anonymize(&m);
    vrf_share_bundle::check(&b)?;
    let tar = vrf_share_bundle::to_tar(&b)?;
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("bundle.tar"), &tar)?;
    // Also unpack it, so the files can be opened directly.
    tar_unpack(&tar, out)?;
    println!(
        "Wrote {} ({:.1} MB). This is exactly what `upload` would send.",
        out.join("bundle.tar").display(),
        tar.len() as f64 / 1e6
    );
    Ok(())
}

fn tar_unpack(tar: &[u8], out: &Path) -> Result<()> {
    vrf_share_bundle::from_tar(tar)?; // proves it round-trips before anyone looks at it
    tar::Archive::new(tar).unpack(out)?;
    Ok(())
}

fn pick_me(m: &core::Match, st: &mut State, me: Option<String>) -> Result<Option<usize>> {
    if let Some(agent) = me {
        let hits: Vec<usize> =
            (0..m.players.len()).filter(|&i| m.players[i].agent.eq_ignore_ascii_case(&agent)).collect();
        return match hits.as_slice() {
            [i] => {
                st.me = Some(m.players[*i].subject.clone());
                st.save()?;
                Ok(Some(*i))
            }
            [] => bail!("nobody played {agent} in this match"),
            _ => bail!("{agent} was played on both teams: run without --me to pick from a list"),
        };
    }
    if let Some(me) = &st.me {
        if let Some(i) = m.players.iter().position(|p| &p.subject == me) {
            return Ok(Some(i));
        }
    }
    if !std::io::stdin().is_terminal() {
        return Ok(None);
    }
    // The replay doesn't say who downloaded it, so ask once and remember (locally only).
    println!("\nWhich player were you?");
    for (i, p) in m.players.iter().enumerate() {
        println!("  {:>2}) {:<10} {}", i + 1, p.agent, p.team);
    }
    print!("Number (Enter to skip): ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    match line.trim().parse::<usize>() {
        Ok(n) if (1..=m.players.len()).contains(&n) => {
            st.me = Some(m.players[n - 1].subject.clone());
            st.save()?;
            Ok(Some(n - 1))
        }
        _ => Ok(None),
    }
}

fn report(path: &Path, me: Option<String>, out: Option<PathBuf>, open_it: bool) -> Result<()> {
    let m = parse(path)?;
    let mut st = State::load();
    let me = pick_me(&m, &mut st, me)?;
    let html = vrf_share_report::render(&m, me);
    let out = match out {
        Some(o) => o,
        None => {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            State::dir().join("reports").join(format!("report-{}.html", &stem[..stem.len().min(8)]))
        }
    };
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&out, html)?;
    println!("Report: {}", out.display());
    if open_it {
        let _ = open::that(&out);
    }
    Ok(())
}

fn status() -> Result<()> {
    let st = State::load();
    println!("State folder: {}", State::dir().display());
    println!("Sharing consent: {}", if st.consent { "given" } else { "not given" });
    println!("Uploads enabled in this build: {}", upload::endpoint().is_some());
    println!("Replays shared: {}", st.uploaded.values().filter(|s| *s == "accepted").count());
    for (fp, s) in &st.uploaded {
        println!("  {}…  {s}", &fp[..12]);
    }
    Ok(())
}

pub const PRIVACY: &str = "\
What vrf-share reads
  Only .vrf replay files you downloaded. It never reads the game's memory or network traffic and
  doesn't need the game to be running.

Reports (`vrf-share report`)
  Made on your computer from the full replay. Nothing in a report is sent anywhere.
  The player you say you were is remembered in a local file, so you aren't asked again.

Shared bundles (`vrf-share upload`, opt-in)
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
  Delete:    `vrf-share forget` deletes everything this computer has shared.

`vrf-share export <replay> -o <folder>` writes the exact bundle so you can check it first.";
