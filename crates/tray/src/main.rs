//! vrf-share tray app (Windows): sits in the notification area, watches the replay folder,
//! opens match reports and, if the player turned it on, shares new competitive matches.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod icon;

#[cfg(windows)]
fn main() {
    if let Err(e) = app::run() {
        let _ = rfd::MessageDialog::new()
            .set_title("vrf-share")
            .set_description(format!("vrf-share stopped: {e:#}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The vrf-share tray app runs on Windows, where VALORANT runs. Use the `vrf-share` command here.");
    std::process::exit(1);
}
