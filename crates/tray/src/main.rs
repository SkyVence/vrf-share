//! vrf-share tray app (Windows): sits in the notification area, watches the replay folder,
//! opens match reports and, if the player turned it on, shares new competitive matches.
//!
//! The same exe installs and uninstalls itself (per user, no admin):
//!   vrf-share-tray.exe                       asks to install when run from outside the install folder
//!   vrf-share-tray.exe --install [--quiet]   install and start the installed copy
//!   vrf-share-tray.exe --uninstall [--quiet] remove it (quiet keeps settings and shared data)
//!   vrf-share-tray.exe --portable            run from here without installing

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod install;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let quiet = has("--quiet");
    let res = if has("--uninstall") {
        uninstall(quiet)
    } else if has("--install") {
        install_and_launch(quiet)
    } else if !has("--portable") && !install::running_installed() {
        first_run()
    } else {
        app::run()
    };
    if let Err(e) = res {
        if quiet {
            std::process::exit(1);
        }
        app::info("vrf-share", &format!("vrf-share stopped: {e:#}"));
    }
}

/// Run from a download: offer to install (or to replace the installed copy).
#[cfg(windows)]
fn first_run() -> anyhow::Result<()> {
    let version = vrf_share_client::update::current();
    if install::is_installed() {
        let text = format!(
            "vrf-share is already installed on this computer.\n\nInstall this copy (version {version}) over it, \
             or open the one that is installed?"
        );
        return match app::choose("vrf-share", &text, &["Install this copy", "Open installed", "Run this copy"]) {
            Some(0) => install_and_launch(false),
            Some(1) => {
                std::process::Command::new(install::install_dir()?.join("vrf-share-tray.exe")).spawn()?;
                Ok(())
            }
            Some(2) => app::run(),
            _ => Ok(()),
        };
    }
    let text = format!(
        "Install vrf-share {version} for this Windows user?\n\n\
         It goes in your user folder (no admin rights needed), adds a Start menu entry, starts with \
         Windows and adds the vrf-share command to your PATH. You can uninstall it from Settings > Apps."
    );
    match app::choose("vrf-share", &text, &["Install", "Run without installing", "Cancel"]) {
        Some(0) => install_and_launch(false),
        Some(1) => app::run(),
        _ => Ok(()),
    }
}

#[cfg(windows)]
fn install_and_launch(quiet: bool) -> anyhow::Result<()> {
    let exe = install::install()?;
    std::process::Command::new(&exe).spawn()?;
    if !quiet {
        app::info(
            "vrf-share",
            "vrf-share is installed.\n\nIts icon is in the notification area (click ^ next to the clock if you \
             don't see it). The vrf-share command works in terminals opened from now on.",
        );
    }
    Ok(())
}

#[cfg(windows)]
fn uninstall(quiet: bool) -> anyhow::Result<()> {
    let mut choice = install::UninstallChoice { delete_local: false, delete_shared: false };
    if !quiet {
        if app::choose("Uninstall vrf-share", "Remove vrf-share from this computer?", &["Uninstall", "Cancel"]) != Some(0) {
            return Ok(());
        }
        let st = vrf_share_client::State::load();
        let shared = st.shared_count();
        if st.token.is_some() && shared > 0 {
            choice.delete_shared = app::choose(
                "Uninstall vrf-share",
                &format!(
                    "You shared {shared} matches. Delete them from the server too?\n\n\
                     Keeping them helps model training; they hold no names or ids."
                ),
                &["Delete them", "Keep them"],
            ) == Some(0);
        }
        choice.delete_local = app::choose(
            "Uninstall vrf-share",
            "Also delete your vrf-share settings and the match reports saved on this computer?",
            &["Delete", "Keep"],
        ) == Some(0);
    }
    install::uninstall(&choice)?;
    if !quiet {
        app::info("vrf-share", "vrf-share was removed.");
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The vrf-share tray app runs on Windows, where VALORANT runs. Use the `vrf-share` command here.");
    std::process::exit(1);
}
