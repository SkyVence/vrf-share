//! Per-user install and uninstall, built into the tray exe so the release needs no installer
//! tool and no admin rights.
//!
//! Install: copies `vrf-share-tray.exe` (and `vrf-share.exe` if it sits next to it) to
//! `%LOCALAPPDATA%\Programs\vrf-share`, adds a Start menu shortcut, an entry in Settings > Apps
//! (HKCU Uninstall key), the user PATH (so `vrf-share` works in any terminal), and starts with Windows. Uninstall reverses all of it; the player
//! chooses whether to delete their local settings/reports and the data they shared.
//! The self-updater replaces files in place, so it keeps working on an installed copy.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use vrf_share_client::{State, api, update};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\vrf-share";
const TRAY_EXE: &str = "vrf-share-tray.exe";
const CLI_EXE: &str = "vrf-share.exe";
/// Signalled by the uninstaller/installer to make a running tray quit.
const QUIT_EVENT: &str = "Local\\vrf-share-tray-quit";

pub fn install_dir() -> Result<PathBuf> {
    Ok(dirs_local()?.join("Programs").join("vrf-share"))
}

fn dirs_local() -> Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).context("LOCALAPPDATA is not set")
}

fn shortcut_path() -> Result<PathBuf> {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from).context("APPDATA is not set")?;
    Ok(appdata.join(r"Microsoft\Windows\Start Menu\Programs\vrf-share.lnk"))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// True when this exe runs from the install folder.
pub fn running_installed() -> bool {
    let (Ok(exe), Ok(dir)) = (std::env::current_exe(), install_dir()) else { return false };
    exe.parent().is_some_and(|p| same_dir(p, &dir))
}

pub fn is_installed() -> bool {
    install_dir().map(|d| d.join(TRAY_EXE).exists()).unwrap_or(false)
}

/// Copy ourselves (and the CLI next to us) into the install folder and register. Returns the
/// installed tray exe.
pub fn install() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let src = exe.parent().context("exe has no folder")?.to_path_buf();
    let dir = install_dir()?;
    std::fs::create_dir_all(&dir).with_context(|| format!("can't create {}", dir.display()))?;
    stop_running_tray();

    let target = dir.join(TRAY_EXE);
    copy_retry(&exe, &target)?;
    let cli = src.join(CLI_EXE);
    if cli.exists() {
        copy_retry(&cli, &dir.join(CLI_EXE))?;
    }
    for doc in ["LICENSE", "NOTICE.md", "README.md"] {
        let _ = std::fs::copy(src.join(doc), dir.join(doc));
    }

    register(&dir)?;
    add_to_path(&dir)?;
    if let Ok(lnk) = shortcut_path()
        && let Ok(l) = mslnk::ShellLink::new(&target)
    {
        let _ = l.create_lnk(lnk);
    }
    crate::app::set_autostart_for(&target, true)?;
    Ok(target)
}

/// Write the Settings > Apps entry (also refreshes the version after a self-update).
pub fn register(dir: &Path) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(UNINSTALL_KEY)?;
    let tray = dir.join(TRAY_EXE);
    key.set_value("DisplayName", &"vrf-share")?;
    key.set_value("DisplayVersion", &update::current().to_string())?;
    key.set_value("Publisher", &"vrf-share contributors")?;
    key.set_value("URLInfoAbout", &format!("https://github.com/{}", update::REPO))?;
    key.set_value("InstallLocation", &dir.display().to_string())?;
    key.set_value("DisplayIcon", &tray.display().to_string())?;
    key.set_value("UninstallString", &format!("\"{}\" --uninstall", tray.display()))?;
    key.set_value("QuietUninstallString", &format!("\"{}\" --uninstall --quiet", tray.display()))?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    let kb = std::fs::read_dir(dir)
        .map(|it| it.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum::<u64>() / 1024)
        .unwrap_or(0);
    key.set_value("EstimatedSize", &(kb as u32))?;
    Ok(())
}

pub struct UninstallChoice {
    pub delete_local: bool,
    pub delete_shared: bool,
}

/// Remove everything `install` added. Must be called from the installed exe or any copy; the
/// running exe deletes itself after it exits.
pub fn uninstall(choice: &UninstallChoice) -> Result<()> {
    stop_running_tray();
    if choice.delete_shared {
        let mut st = State::load();
        if st.token.is_some() {
            api::forget(&mut st).context("couldn't delete the shared data on the server")?;
        }
    }
    crate::app::set_autostart(false)?;
    let _ = remove_from_path(&install_dir()?);
    let _ = std::fs::remove_file(shortcut_path()?);
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(UNINSTALL_KEY);
    if choice.delete_local {
        let _ = std::fs::remove_dir_all(State::dir());
    }

    let dir = install_dir()?;
    let exe = std::env::current_exe()?;
    let inside = exe.parent().is_some_and(|p| same_dir(p, &dir));
    if dir.exists() {
        for entry in std::fs::read_dir(&dir)?.flatten() {
            let p = entry.path();
            if inside && same_dir(&p, &exe) {
                continue;
            }
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
        if inside {
            // The running exe can't delete itself directly: self_replace schedules it.
            self_replace::self_delete_outside_path(&dir)?;
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    Ok(())
}

// --- PATH (HKCU\Environment\Path, the per-user part of PATH) -------------------------------

fn read_user_path(key: &RegKey) -> (String, winreg::enums::RegType) {
    match key.get_raw_value("Path") {
        Ok(v) => {
            let words: Vec<u16> = v.bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            (String::from_utf16_lossy(&words).trim_end_matches('\0').to_string(), v.vtype)
        }
        Err(_) => (String::new(), winreg::enums::REG_EXPAND_SZ),
    }
}

fn write_user_path(key: &RegKey, value: &str, vtype: winreg::enums::RegType) -> Result<()> {
    if value.is_empty() {
        let _ = key.delete_value("Path");
    } else {
        let bytes: Vec<u8> = value.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect();
        key.set_raw_value("Path", &winreg::RegValue { bytes: bytes.into(), vtype })?;
    }
    broadcast_env_change();
    Ok(())
}

fn same_entry(entry: &str, dir: &str) -> bool {
    entry.trim().trim_end_matches('\\').eq_ignore_ascii_case(dir.trim_end_matches('\\'))
}

/// Add the install folder to the user's PATH so `vrf-share` works from any new terminal. Keeps
/// the value's type (REG_EXPAND_SZ keeps %VARS% working) and the other entries untouched.
pub fn add_to_path(dir: &Path) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey("Environment")?;
    let (path, vtype) = read_user_path(&key);
    let dir = dir.display().to_string();
    if path.split(';').any(|e| same_entry(e, &dir)) {
        return Ok(());
    }
    let new = if path.trim().is_empty() { dir } else { format!("{};{dir}", path.trim_end_matches(';')) };
    write_user_path(&key, &new, vtype)
}

pub fn remove_from_path(dir: &Path) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey("Environment")?;
    let (path, vtype) = read_user_path(&key);
    let dir = dir.display().to_string();
    if !path.split(';').any(|e| same_entry(e, &dir)) {
        return Ok(());
    }
    let kept: Vec<&str> = path.split(';').filter(|e| !e.is_empty() && !same_entry(e, &dir)).collect();
    write_user_path(&key, &kept.join(";"), vtype)
}

/// Tell Explorer (and so new terminals) that the environment changed.
fn broadcast_env_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let env = wide("Environment");
    let mut result = 0usize;
    // SAFETY: lParam points to a NUL-terminated string that outlives the call.
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, env.as_ptr() as isize, SMTO_ABORTIFHUNG, 5000, &mut result);
    }
}

fn copy_retry(from: &Path, to: &Path) -> Result<()> {
    if same_dir(from, to) {
        return Ok(());
    }
    let mut last = None;
    for _ in 0..20 {
        match std::fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(e) => last = Some(e),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(last.unwrap()).with_context(|| format!("can't write {} (is vrf-share still running?)", to.display()))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Ask a running tray to quit and wait until it has released its lock. The quit event is
/// per Windows session (`Local\`), so a tray in another session (e.g. uninstall run over SSH or
/// from another logon) doesn't see it: then the installed tray's process is ended instead.
pub fn stop_running_tray() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    if crate::app::lock_free() {
        return;
    }
    let name = wide(QUIT_EVENT);
    // SAFETY: plain Win32 calls with a valid NUL-terminated name; the handle is closed.
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if !h.is_null() {
            SetEvent(h);
            CloseHandle(h);
        }
    }
    if wait_lock_free(Duration::from_secs(5)) {
        return;
    }
    kill_installed_trays();
    wait_lock_free(Duration::from_secs(5));
}

fn wait_lock_free(timeout: Duration) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        if crate::app::lock_free() {
            std::thread::sleep(Duration::from_millis(300)); // let the exe unmap
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// End every vrf-share-tray.exe running from the install folder (except this process).
fn kill_installed_trays() {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
        TerminateProcess,
    };
    let Ok(dir) = install_dir() else { return };
    let target = dir.join(TRAY_EXE);
    let me = std::process::id();
    // SAFETY: ToolHelp snapshot walk with a correctly sized entry; every handle is closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e) != 0;
        while more {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let exe_name = String::from_utf16_lossy(&e.szExeFile[..n]);
            if e.th32ProcessID != me && exe_name.eq_ignore_ascii_case(TRAY_EXE) {
                let h = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
                if !h.is_null() {
                    let mut buf = [0u16; 1024];
                    let mut len = buf.len() as u32;
                    if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0 {
                        let path = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
                        if same_dir(&path, &target) {
                            TerminateProcess(h, 0);
                        }
                    }
                    CloseHandle(h);
                }
            }
            more = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
}

/// Call `on_quit` when another process asks this tray to quit.
pub fn listen_for_quit(on_quit: impl FnOnce() + Send + 'static) {
    use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
    let name = wide(QUIT_EVENT);
    // SAFETY: creates (or opens) a named auto-reset event; the handle lives for the process.
    let h = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if h.is_null() {
        return;
    }
    let h = h as usize; // raw handles aren't Send; the value is
    std::thread::spawn(move || {
        // SAFETY: the handle stays open for the life of the process.
        unsafe { WaitForSingleObject(h as _, INFINITE) };
        on_quit();
    });
}
