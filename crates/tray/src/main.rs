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
mod icon;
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
    let text = if install::is_installed() {
        format!(
            "vrf-share is already installed. Install this copy (version {version}) over it?\n\n\
             Yes: install it.  No: open the installed vrf-share.  Cancel: run this copy without installing."
        )
    } else {
        format!(
            "Install vrf-share {version} for this Windows user?\n\nIt goes in your user folder (no admin rights), \
             adds a Start menu entry and starts with Windows. Uninstall it from Settings > Apps.\n\n\
             Yes: install.  No: run it from here without installing.  Cancel: quit."
        )
    };
    let answer = rfd::MessageDialog::new()
        .set_title("vrf-share")
        .set_description(text)
        .set_buttons(rfd::MessageButtons::YesNoCancel)
        .set_level(rfd::MessageLevel::Info)
        .show();
    let installed = install::is_installed();
    match answer {
        rfd::MessageDialogResult::Yes => install_and_launch(false),
        rfd::MessageDialogResult::No if installed => {
            std::process::Command::new(install::install_dir()?.join("vrf-share-tray.exe")).spawn()?;
            Ok(())
        }
        rfd::MessageDialogResult::No => app::run(),
        rfd::MessageDialogResult::Cancel if installed => app::run(),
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
            "vrf-share is installed. Its icon is in the notification area (click ^ next to the clock if you don't see it).",
        );
    }
    Ok(())
}

#[cfg(windows)]
fn uninstall(quiet: bool) -> anyhow::Result<()> {
    let mut choice = install::UninstallChoice { delete_local: false, delete_shared: false };
    if !quiet {
        if !app::confirm("Uninstall vrf-share?", "Remove vrf-share from this computer?") {
            return Ok(());
        }
        let st = vrf_share_client::State::load();
        let shared = st.shared_count();
        if st.token.is_some() && shared > 0 {
            choice.delete_shared = app::confirm(
                "Shared matches",
                &format!(
                    "You shared {shared} matches. Delete them from the server too?\n\n\
                     No keeps them for model training (they hold no names or ids)."
                ),
            );
        }
        choice.delete_local = app::confirm(
            "Settings and reports",
            "Also delete your vrf-share settings and the match reports saved on this computer?",
        );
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
