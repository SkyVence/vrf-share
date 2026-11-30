//! Tray menu (UI thread) + a worker thread that scans the replay folder, shares, makes reports
//! and checks for updates. The worker never touches the UI directly: it sends `Ui` events.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use vrf_share_client::{PRIVACY, State, api, update};
use vrf_share_core as core;

const SCAN_EVERY: Duration = Duration::from_secs(60);
/// A replay younger than this may still be downloading.
const SETTLE: Duration = Duration::from_secs(30);
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Worker -> UI.
enum Ui {
    Status(String),
    Restart,
    Quit,
    Menu(MenuEvent),
}

/// UI -> worker.
enum Job {
    ShareNow,
    OpenReport,
    CheckUpdate { manual: bool },
    Rescan,
}

pub fn run() -> Result<()> {
    let _lock = match single_instance()? {
        Some(l) => l,
        None => return Ok(()), // already running: the existing icon is in the tray
    };

    let event_loop = EventLoopBuilder::<Ui>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    {
        let proxy = proxy.clone();
        let handler: std::sync::Arc<dyn Fn(MenuEvent) + Send + Sync> = std::sync::Arc::new(move |e| {
            let _ = proxy.send_event(Ui::Menu(e));
        });
        MenuEvent::set_event_handler(Some(handler));
    }

    {
        let proxy = proxy.clone();
        crate::install::listen_for_quit(move || {
            let _ = proxy.send_event(Ui::Quit);
        });
    }
    let installed = crate::install::running_installed();
    if installed && let Ok(dir) = crate::install::install_dir() {
        let _ = crate::install::register(&dir); // keeps the version in Settings > Apps current after updates
        update::clean_leftovers(&dir);
    }

    let st = State::load();
    let can_share = api::endpoint().is_some();
    let status = MenuItem::new("Starting…", false, None);
    let report = MenuItem::new("Open report for my latest match", true, None);
    let share_now = MenuItem::new("Share new competitive matches now", can_share, None);
    let auto_share = CheckMenuItem::new("Share new competitive matches automatically", can_share, st.auto_share, None);
    let auto_update = CheckMenuItem::new("Install updates automatically", true, st.auto_update, None);
    let autostart = CheckMenuItem::new("Start with Windows", true, autostart_enabled(), None);
    let folder = MenuItem::new("Open replay folder", true, None);
    let privacy = MenuItem::new("What is shared…", true, None);
    let forget = MenuItem::new("Delete everything I shared…", can_share, None);
    let check = MenuItem::new("Check for updates", true, None);
    let uninstall = MenuItem::new("Uninstall vrf-share…", installed, None);
    let quit = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &status,
        &PredefinedMenuItem::separator(),
        &report,
        &share_now,
        &auto_share,
        &PredefinedMenuItem::separator(),
        &folder,
        &privacy,
        &forget,
        &PredefinedMenuItem::separator(),
        &auto_update,
        &autostart,
        &check,
        &PredefinedMenuItem::separator(),
        &uninstall,
        &quit,
    ])?;

    let (jobs_tx, jobs_rx) = mpsc::channel::<Job>();
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || worker(jobs_rx, proxy));
    }

    let mut tray: Option<TrayIcon> = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                let icon = Icon::from_rgba(vrf_share_winres::icon::rgba(32), 32, 32).expect("valid icon");
                tray = TrayIconBuilder::new()
                    .with_menu(Box::new(menu.clone()))
                    .with_tooltip("vrf-share")
                    .with_icon(icon)
                    .build()
                    .ok();
            }
            Event::UserEvent(Ui::Status(text)) => {
                status.set_text(&text);
                if let Some(t) = &tray {
                    let _ = t.set_tooltip(Some(format!("vrf-share: {text}")));
                }
            }
            Event::UserEvent(Ui::Quit) => {
                tray.take();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(Ui::Restart) => {
                tray.take();
                let _ = std::process::Command::new(std::env::current_exe().unwrap_or_default()).spawn();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(Ui::Menu(e)) => {
                let id = e.id;
                if id == *report.id() {
                    let _ = jobs_tx.send(Job::OpenReport);
                } else if id == *share_now.id() {
                    if ensure_consent() {
                        let _ = jobs_tx.send(Job::ShareNow);
                    }
                } else if id == *auto_share.id() {
                    let on = auto_share.is_checked() && ensure_consent();
                    auto_share.set_checked(on);
                    let mut st = State::load();
                    st.auto_share = on;
                    let _ = st.save();
                    let _ = jobs_tx.send(Job::Rescan);
                } else if id == *auto_update.id() {
                    let mut st = State::load();
                    st.auto_update = auto_update.is_checked();
                    let _ = st.save();
                } else if id == *autostart.id() {
                    if let Err(e) = set_autostart(autostart.is_checked()) {
                        info("vrf-share", &format!("Couldn't change the startup setting: {e:#}"));
                    }
                    autostart.set_checked(autostart_enabled());
                } else if id == *folder.id() {
                    if let Some(d) = core::default_replay_dir() {
                        let _ = std::fs::create_dir_all(&d);
                        let _ = open::that(d);
                    }
                } else if id == *privacy.id() {
                    info("What vrf-share shares", PRIVACY);
                } else if id == *forget.id() {
                    if choose("vrf-share", "Delete everything this computer has shared?\n\nThis deletes every match shared from this computer on the server and turns sharing off.", &["Delete everything", "Cancel"]) == Some(0) {
                        let mut st = State::load();
                        match api::forget(&mut st) {
                            Ok(()) => {
                                auto_share.set_checked(false);
                                info("vrf-share", "Deleted. Sharing is off.");
                            }
                            Err(e) => info("vrf-share", &format!("Couldn't delete: {e:#}")),
                        }
                        let _ = jobs_tx.send(Job::Rescan);
                    }
                } else if id == *check.id() {
                    let _ = jobs_tx.send(Job::CheckUpdate { manual: true });
                } else if id == *uninstall.id() {
                    // The uninstaller asks this process to quit through the quit event.
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--uninstall").spawn();
                    }
                } else if id == *quit.id() {
                    tray.take();
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    });
}

/// One tray per user: a lock file in the state folder (released when the process exits).
/// True when no tray holds the lock (used by the installer to wait for a tray to exit).
pub fn lock_free() -> bool {
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(State::dir().join("tray.lock"))
    else {
        return true;
    };
    f.try_lock().is_ok()
}

fn single_instance() -> Result<Option<std::fs::File>> {
    std::fs::create_dir_all(State::dir())?;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(State::dir().join("tray.lock"))?;
    // After a self-update the old process may still be exiting: retry briefly.
    for _ in 0..20 {
        if f.try_lock().is_ok() {
            return Ok(Some(f));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(None)
}

fn ensure_consent() -> bool {
    let mut st = State::load();
    if st.consent {
        return true;
    }
    let yes = choose("Share anonymous match data?", &format!("{PRIVACY}\n\nShare anonymous match data on these terms?"), &["Share", "Don't share"]) == Some(0);
    if yes {
        st.consent = true;
        let _ = st.save();
    }
    yes
}

/// A dialog with up to three labelled buttons; returns the index of the one clicked (None if
/// closed). Labels must differ.
pub fn choose(title: &str, text: &str, buttons: &[&str]) -> Option<usize> {
    let b = match buttons {
        [a] => rfd::MessageButtons::OkCustom(a.to_string()),
        [a, b] => rfd::MessageButtons::OkCancelCustom(a.to_string(), b.to_string()),
        [a, b, c] => rfd::MessageButtons::YesNoCancelCustom(a.to_string(), b.to_string(), c.to_string()),
        _ => panic!("1 to 3 buttons"),
    };
    let r = rfd::MessageDialog::new().set_title(title).set_description(text).set_buttons(b).set_level(rfd::MessageLevel::Info).show();
    match r {
        rfd::MessageDialogResult::Custom(label) => buttons.iter().position(|b| *b == label),
        _ => None,
    }
}

pub fn info(title: &str, text: &str) {
    rfd::MessageDialog::new().set_title(title).set_description(text).set_level(rfd::MessageLevel::Info).show();
}

fn autostart_enabled() -> bool {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>("vrf-share"))
        .is_ok()
}

pub fn set_autostart(on: bool) -> Result<()> {
    set_autostart_for(&std::env::current_exe()?, on)
}

pub fn set_autostart_for(exe: &Path, on: bool) -> Result<()> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)?;
    if on {
        key.set_value("vrf-share", &format!("\"{}\"", exe.display()))?;
    } else {
        let _ = key.delete_value("vrf-share");
    }
    Ok(())
}

// --- worker ---------------------------------------------------------------------------------

fn worker(jobs: Receiver<Job>, ui: EventLoopProxy<Ui>) {
    let say = |s: String| {
        let _ = ui.send_event(Ui::Status(s));
    };
    let mut first = true;
    // "Update x available" stays in the status line until it's installed.
    let mut note: Option<String> = None;
    let status = |note: &Option<String>, s: String| match note {
        Some(n) => format!("{s} · {n}"),
        None => s,
    };
    loop {
        let job = if first {
            first = false;
            Ok(Job::CheckUpdate { manual: false })
        } else {
            jobs.recv_timeout(SCAN_EVERY)
        };
        match job {
            Ok(Job::ShareNow) => say(status(&note, share_pending(&say, true))),
            Ok(Job::OpenReport) => say(match open_latest_report() {
                Ok(s) => s,
                Err(e) => format!("Report failed: {e:#}"),
            }),
            Ok(Job::CheckUpdate { manual }) => {
                if let Some(msg) = update_step(manual, &ui) {
                    note = Some(msg);
                }
                say(status(&note, share_pending(&say, false)));
            }
            Ok(Job::Rescan) | Err(RecvTimeoutError::Timeout) => {
                if let Some(msg) = update_step(false, &ui) {
                    note = Some(msg);
                }
                say(status(&note, share_pending(&say, false)));
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn replays() -> Result<Vec<PathBuf>> {
    let dir = core::default_replay_dir().context("no replay folder")?;
    if !dir.exists() {
        return Ok(Vec::new());
    }
    Ok(core::find_replays(&dir)?)
}

fn settled(p: &Path) -> bool {
    p.metadata()
        .and_then(|m| m.modified())
        .map(|t| SystemTime::now().duration_since(t).unwrap_or_default() >= SETTLE)
        .unwrap_or(false)
}

/// Share every settled, unshared replay if sharing is on (or `force`). Returns the status line.
fn share_pending(say: &impl Fn(String), force: bool) -> String {
    let mut st = State::load();
    let files = match replays() {
        Ok(f) => f,
        Err(e) => return format!("Can't read the replay folder: {e:#}"),
    };
    if api::endpoint().is_none() {
        return format!("{} replays · sharing needs the official release", files.len());
    }
    if (st.auto_share || force) && st.consent {
        let todo: Vec<&PathBuf> = files
            .iter()
            .filter(|p| settled(p))
            .filter(|p| core::fingerprint(p).map(|fp| !st.done(&fp)).unwrap_or(false))
            .collect();
        for (i, p) in todo.iter().enumerate() {
            say(format!("Sharing {} of {}…", i + 1, todo.len()));
            let _ = api::share(p, &mut st);
        }
    }
    let shared = st.shared_count();
    let mode = if st.auto_share && st.consent { "sharing automatically" } else { "sharing off" };
    format!("{} replays · {shared} shared · {mode}", files.len())
}

fn open_latest_report() -> Result<String> {
    let path = replays()?.into_iter().next().context("no replays yet: download one from your match history")?;
    let m = core::parse(&path)?;
    let st = State::load();
    let me = vrf_share_client::remembered_me(&m, &st);
    let out = vrf_share_client::write_report(&path, &m, me, None)?;
    open::that(&out)?;
    Ok(format!("Opened the report for {}", m.map))
}

/// Returns a status message when there is something to say.
fn update_step(manual: bool, ui: &EventLoopProxy<Ui>) -> Option<String> {
    let mut st = State::load();
    let rel = if manual {
        match update::check() {
            Ok(r) => r,
            Err(e) => {
                info("vrf-share", &format!("Couldn't check for updates: {e:#}"));
                return None;
            }
        }
    } else {
        update::check_daily(&mut st)
    };
    let Some(rel) = rel else {
        if manual {
            info("vrf-share", &format!("vrf-share {} is the latest version.", update::current()));
        }
        return None;
    };
    let install = st.auto_update
        || (manual && choose("vrf-share", &format!("vrf-share {} is available (you have {}).", rel.version, update::current()), &["Update now", "Later"]) == Some(0));
    if !install {
        return Some(format!("Update {} available", rel.version));
    }
    match update::install(&rel) {
        Ok(_) => {
            let _ = ui.send_event(Ui::Restart);
            Some(format!("Updated to {}, restarting…", rel.version))
        }
        Err(e) => Some(format!("Update failed: {e:#}")),
    }
}
