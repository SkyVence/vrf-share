//! Self-update from the project's GitHub releases.
//!
//! A release has one zip per target (`vrf-share-<tag>-<target>.zip`) and `SHA256SUMS.txt`. The
//! updater downloads the zip for this build's target, checks its SHA-256 against the sums file,
//! and replaces the running executable (plus any sibling vrf-share executables in the same zip
//! and folder, so the CLI and the tray stay on the same version).

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::state::State;

pub const REPO: &str = "SkyVence/vrf-share";
pub const TARGET: &str = env!("VRF_SHARE_TARGET");
const CHECK_EVERY_S: u64 = 24 * 3600;
const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Release {
    pub tag: String,
    pub version: semver::Version,
    pub zip_url: String,
    pub zip_name: String,
    pub sums_url: String,
    pub notes_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

pub fn current() -> semver::Version {
    semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("crate version is semver")
}

fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>> {
    let res = crate::api::http()
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .with_context(|| format!("can't reach {url}"))?;
    if !res.status().is_success() {
        bail!("{url}: HTTP {}", res.status());
    }
    Ok(res)
}

fn latest_url() -> String {
    #[cfg(feature = "test-updates")]
    if let Ok(u) = std::env::var("VRF_SHARE_UPDATE_URL") {
        return u;
    }
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

/// The latest published release, if it is newer than this build and has a zip for this target.
pub fn check() -> Result<Option<Release>> {
    let url = latest_url();
    let r: GhRelease = get(&url)?.body_mut().read_json()?;
    if r.draft || r.prerelease {
        return Ok(None);
    }
    let version = semver::Version::parse(r.tag_name.trim_start_matches('v'))
        .with_context(|| format!("release tag {} isn't a version", r.tag_name))?;
    if version <= current() {
        return Ok(None);
    }
    let zip_name = format!("vrf-share-{}-{TARGET}.zip", r.tag_name);
    let zip = r.assets.iter().find(|a| a.name == zip_name);
    let sums = r.assets.iter().find(|a| a.name == "SHA256SUMS.txt");
    let (Some(zip), Some(sums)) = (zip, sums) else { return Ok(None) };
    Ok(Some(Release {
        tag: r.tag_name.clone(),
        version,
        zip_url: zip.browser_download_url.clone(),
        zip_name,
        sums_url: sums.browser_download_url.clone(),
        notes_url: r.html_url,
    }))
}

/// `check`, at most once a day; errors (offline, private repo) count as "no update".
pub fn check_daily(st: &mut State) -> Option<Release> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now.saturating_sub(st.last_update_check) < CHECK_EVERY_S {
        return None;
    }
    st.last_update_check = now;
    let _ = st.save();
    check().ok().flatten()
}

fn download(url: &str) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    get(url)?.body_mut().as_reader().take(MAX_DOWNLOAD).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Download, verify and install a release. Returns the executables replaced. The running
/// program keeps running the old code until it restarts.
pub fn install(rel: &Release) -> Result<Vec<PathBuf>> {
    let zip = download(&rel.zip_url)?;
    let sums = String::from_utf8(download(&rel.sums_url)?)?;
    let expected = sums
        .lines()
        .find_map(|l| {
            let (hash, name) = l.split_once(char::is_whitespace)?;
            (name.trim().trim_start_matches('*') == rel.zip_name).then(|| hash.to_ascii_lowercase())
        })
        .with_context(|| format!("{} is not listed in SHA256SUMS.txt", rel.zip_name))?;
    let actual = hex::encode(Sha256::digest(&zip));
    if actual != expected {
        bail!("download corrupted: SHA-256 {actual} != {expected}");
    }

    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("executable has no folder")?.to_path_buf();
    clean_leftovers(&dir);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip))?;
    let mut replaced = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(name) = entry.enclosed_name().and_then(|p| p.file_name().map(|n| n.to_owned())) else { continue };
        let name_str = name.to_string_lossy().to_string();
        if !name_str.starts_with("vrf-share") || name_str.ends_with(".md") {
            continue;
        }
        let target = dir.join(&name);
        let is_self = same_file(&target, &exe);
        // Only replace programs that are already installed here, plus ourselves.
        if !is_self && !target.exists() {
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        let tmp = dir.join(format!(".{name_str}.new"));
        std::fs::write(&tmp, &data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        if is_self {
            self_replace::self_replace(&tmp)?;
            let _ = std::fs::remove_file(&tmp);
        } else if std::fs::rename(&tmp, &target).is_err() {
            // Windows can't overwrite a running exe (e.g. the tray while the CLI updates), but
            // it can rename it: move it aside, put the new one in place. The running program
            // keeps its old code until it restarts; the aside copy is deleted next time.
            let aside = dir.join(format!(".{name_str}.old"));
            let _ = std::fs::remove_file(&aside);
            std::fs::rename(&target, &aside)
                .and_then(|_| std::fs::rename(&tmp, &target))
                .with_context(|| format!("can't replace {}", target.display()))?;
        }
        replaced.push(target);
    }
    if replaced.is_empty() {
        bail!("the release zip has no executable for this install");
    }
    Ok(replaced)
}

/// Remove `.<name>.new` / `.<name>.old` files left by an earlier update (ignores files still in use).
pub fn clean_leftovers(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with(".vrf-share") && (name.ends_with(".new") || name.ends_with(".old")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}
