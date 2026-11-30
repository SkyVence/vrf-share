//! `vrf-share`: match reports from your VALORANT replays, and opt-in anonymous data sharing.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use vrf_share_client::{PRIVACY, State, api, update};
use vrf_share_core as core;

#[derive(Parser)]
#[command(name = "vrf-share", version, about, long_about = ABOUT)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

const ABOUT: &str = "Reads VALORANT replay files (.vrf) you have downloaded. It never touches the game, \
its memory or its network traffic.\n\n`report` builds a match report on your computer. `upload` (opt-in) \
sends an anonymous copy of competitive matches to train position models: no names, account ids, \
match id or dates. Run `vrf-share privacy` for the full list.";

#[derive(Subcommand)]
enum Cmd {
    /// List replays in the replay folder.
    Scan {
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Also read each replay to show map, queue and score (about 2 s per replay).
        #[arg(long)]
        details: bool,
    },
    /// Build an HTML report for a replay (default: the newest) and open it.
    Report {
        replay: Option<PathBuf>,
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Your agent in that match, if you don't want to be asked.
        #[arg(long)]
        me: Option<String>,
        /// Where to write the report (default: the vrf-share folder).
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
    /// Share anonymous bundles of competitive matches (official release builds only).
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
    /// Install the latest release from GitHub.
    Update {
        /// Only say whether an update exists.
        #[arg(long)]
        check: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    let is_update = matches!(cli.cmd, Cmd::Update { .. });
    let res = run(cli);
    if !is_update {
        nudge_update();
    }
    if let Err(e) = res {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

/// Official builds look for a new release once a day and mention it.
fn nudge_update() {
    if api::endpoint().is_none() || !std::io::stderr().is_terminal() {
        return;
    }
    let mut st = State::load();
    if let Some(rel) = update::check_daily(&mut st) {
        eprintln!("\nvrf-share {} is available (you have {}). Run `vrf-share update`.", rel.version, update::current());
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
        Cmd::Scan { dir, details } => scan(&replay_dir(dir)?, details),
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
            upload(&files, yes)
        }
        Cmd::Status => status(),
        Cmd::Forget { yes } => {
            if !(yes || ask("Delete everything this computer has shared?")?) {
                bail!("cancelled");
            }
            let mut st = State::load();
            api::forget(&mut st)?;
            println!("Deleted. Sharing is off until you upload again.");
            Ok(())
        }
        Cmd::Privacy => {
            println!("{PRIVACY}");
            Ok(())
        }
        Cmd::Update { check } => self_update(check),
    }
}

fn ask(question: &str) -> Result<bool> {
    if !std::io::stdin().is_terminal() {
        return Ok(false);
    }
    print!("{question} [y/N] ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(matches!(line.trim(), "y" | "Y" | "yes"))
}

fn scan(dir: &Path, details: bool) -> Result<()> {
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
        let status = shared.unwrap_or_else(|| "not shared".into());
        let info = if details {
            match core::parse(&f) {
                Ok(m) => {
                    let red = m.rounds.iter().filter(|r| r.winner_team.as_deref() == Some("red")).count();
                    let blue = m.rounds.iter().filter(|r| r.winner_team.as_deref() == Some("blue")).count();
                    format!("{:<8} {:<12} {red:>2}-{blue:<2}  ", m.map, core::classify(&m).as_str())
                }
                Err(e) => format!("{:<28}", format!("unreadable: {e}").chars().take(27).collect::<String>()),
            }
        } else {
            String::new()
        };
        println!("  {name:<44} {size:>4} MB  {info}{status}");
    }
    Ok(())
}

fn parse(path: &Path) -> Result<core::Match> {
    eprintln!("Reading {} …", path.display());
    let m = core::parse(path)?;
    eprintln!(
        "  {} · {} · {} rounds · {} kills · {} casts · {} movement samples",
        m.map,
        core::classify(&m).as_str(),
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
    vrf_share_bundle::from_tar(&tar)?; // proves it round-trips before anyone looks at it
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("bundle.tar"), &tar)?;
    tar::Archive::new(&tar[..]).unpack(out)?;
    println!(
        "Wrote {} ({:.1} MB). This is exactly what `upload` would send.",
        out.join("bundle.tar").display(),
        tar.len() as f64 / 1e6
    );
    if core::classify(&m) != core::Queue::Competitive {
        println!("Note: this isn't a competitive match, so `upload` would skip it.");
    }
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
    if let Some(i) = vrf_share_client::remembered_me(m, st) {
        return Ok(Some(i));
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
    let out = vrf_share_client::write_report(path, &m, me, out)?;
    println!("Report: {}", out.display());
    if open_it {
        let _ = open::that(&out);
    }
    Ok(())
}

fn upload(files: &[PathBuf], yes: bool) -> Result<()> {
    if api::endpoint().is_none() {
        bail!("this build can't upload: uploads only work in the official release from GitHub. `report` and `export` work here.");
    }
    let mut st = State::load();
    if !st.consent {
        println!("{PRIVACY}\n");
        if !(yes || ask("Share anonymous bundles on these terms?")?) {
            bail!("nothing shared (consent not given)");
        }
        st.consent = true;
        st.save()?;
    }
    let (mut sent, mut skipped, mut failed) = (0, 0, 0);
    for path in files {
        let outcome = api::share(path, &mut st);
        println!("  {}: {}", path.file_name().unwrap_or_default().to_string_lossy(), outcome.label());
        match outcome {
            api::Outcome::Accepted => sent += 1,
            api::Outcome::Duplicate | api::Outcome::Skipped(_) => skipped += 1,
            api::Outcome::Rejected(_) | api::Outcome::Failed(_) => failed += 1,
        }
    }
    println!("Shared {sent}, skipped {skipped}, {failed} not shared.");
    Ok(())
}

fn status() -> Result<()> {
    let st = State::load();
    println!("vrf-share {} ({})", update::current(), update::TARGET);
    println!("State folder: {}", State::dir().display());
    println!("Sharing consent: {}", if st.consent { "given" } else { "not given" });
    println!("Uploads enabled in this build: {}", api::endpoint().is_some());
    println!("Replays shared: {}", st.shared_count());
    for (fp, s) in &st.uploaded {
        println!("  {}…  {s}", &fp[..12]);
    }
    Ok(())
}

fn self_update(check_only: bool) -> Result<()> {
    let Some(rel) = update::check()? else {
        println!("vrf-share {} is the latest version.", update::current());
        return Ok(());
    };
    println!("vrf-share {} is available (you have {}): {}", rel.version, update::current(), rel.notes_url);
    if check_only {
        return Ok(());
    }
    let replaced = update::install(&rel)?;
    for p in replaced {
        println!("  updated {}", p.display());
    }
    println!("Done.");
    Ok(())
}
