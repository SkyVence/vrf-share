//! Upload to the vrf-share API (DESIGN.md §2.4).
//!
//! The endpoint and client key are compiled in by the official release workflow from repository
//! secrets. Builds from source have neither, so they can report and export but not upload. Debug
//! builds also read `VRF_SHARE_ENDPOINT` / `VRF_SHARE_CLIENT_KEY` at run time, for local testing.
//!
//! The client key is not a secret once a binary ships; it only keeps casual traffic out. The
//! server re-checks every bundle (see `vrf_share_bundle::check`).

use std::io::{IsTerminal, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use vrf_share_core as core;

use crate::state::State;

pub struct Endpoint {
    pub base: String,
    pub key: String,
}

pub fn endpoint() -> Option<Endpoint> {
    let baked = option_env!("VRF_SHARE_ENDPOINT").zip(option_env!("VRF_SHARE_CLIENT_KEY"));
    if let Some((base, key)) = baked {
        return Some(Endpoint { base: base.trim_end_matches('/').into(), key: key.into() });
    }
    if cfg!(debug_assertions) {
        let base = std::env::var("VRF_SHARE_ENDPOINT").ok()?;
        let key = std::env::var("VRF_SHARE_CLIENT_KEY").unwrap_or_default();
        return Some(Endpoint { base: base.trim_end_matches('/').into(), key });
    }
    None
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .user_agent(concat!("vrf-share/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

#[derive(Deserialize)]
struct Registered {
    install_id: String,
    token: String,
}

#[derive(Deserialize)]
struct Created {
    upload_id: String,
}

#[derive(Deserialize, Default)]
struct ApiError {
    #[serde(default)]
    error: String,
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

fn ensure_registered(ep: &Endpoint, http: &ureq::Agent, st: &mut State) -> Result<String> {
    if let Some(t) = &st.token {
        return Ok(t.clone());
    }
    let mut res = http.post(format!("{}/v1/register", ep.base)).header("X-Client-Key", &ep.key).send_empty()?;
    if !res.status().is_success() {
        let e: ApiError = res.body_mut().read_json().unwrap_or_default();
        bail!("registration refused ({}): {}", res.status(), e.error);
    }
    let r: Registered = res.body_mut().read_json()?;
    st.install_id = Some(r.install_id);
    st.token = Some(r.token.clone());
    st.save()?;
    Ok(r.token)
}

pub fn upload(files: &[PathBuf], yes: bool) -> Result<()> {
    let Some(ep) = endpoint() else {
        bail!("this build can't upload: uploads only work in the official release from GitHub. `report` and `export` work here.");
    };
    let mut st = State::load();
    if !st.consent {
        println!("{}\n", crate::PRIVACY);
        if !(yes || ask("Share anonymous bundles on these terms?")?) {
            bail!("nothing shared (consent not given)");
        }
        st.consent = true;
        st.save()?;
    }
    let http = agent();
    let token = ensure_registered(&ep, &http, &mut st)?;
    let (mut sent, mut skipped, mut failed) = (0, 0, 0);
    for path in files {
        let fp = core::fingerprint(path).with_context(|| format!("can't read {}", path.display()))?;
        if st.uploaded.get(&fp).is_some_and(|s| s == "accepted" || s == "duplicate") {
            skipped += 1;
            continue;
        }
        let outcome = upload_one(&ep, &http, &token, path, &fp);
        let label = match &outcome {
            Ok(s) => s.clone(),
            Err(e) => format!("failed: {e:#}"),
        };
        println!("  {}: {label}", path.file_name().unwrap_or_default().to_string_lossy());
        match outcome {
            Ok(s) if s == "accepted" => sent += 1,
            Ok(s) if s == "duplicate" => skipped += 1,
            _ => failed += 1,
        }
        // Network failures are retried next time; refusals are remembered.
        if !label.starts_with("failed") {
            st.uploaded.insert(fp, label);
            st.save()?;
        }
    }
    println!("Shared {sent}, skipped {skipped} already shared, {failed} failed.");
    Ok(())
}

fn upload_one(ep: &Endpoint, http: &ureq::Agent, token: &str, path: &std::path::Path, fp: &str) -> Result<String> {
    let m = core::parse(path)?;
    let b = core::anonymize(&m);
    vrf_share_bundle::check(&b)?;
    let tar = vrf_share_bundle::to_tar(&b)?;
    let auth = format!("Bearer {token}");
    let meta = serde_json::json!({
        "fingerprint": fp,
        "size": tar.len(),
        "format_version": vrf_share_bundle::FORMAT_VERSION,
        "client_version": env!("CARGO_PKG_VERSION"),
        "game_build": b.manifest.game_build,
    });
    let mut res = http.post(format!("{}/v1/uploads", ep.base)).header("Authorization", &auth).send_json(&meta)?;
    match res.status().as_u16() {
        409 => return Ok("duplicate".into()),
        200 | 201 => {}
        s => {
            let e: ApiError = res.body_mut().read_json().unwrap_or_default();
            if (400..500).contains(&s) {
                return Ok(format!("rejected: {}", e.error));
            }
            bail!("server error {s}: {}", e.error);
        }
    }
    let c: Created = res.body_mut().read_json()?;
    let mut res = http
        .put(format!("{}/v1/uploads/{}", ep.base, c.upload_id))
        .header("Authorization", &auth)
        .header("Content-Type", "application/x-tar")
        .send(&tar[..])?;
    match res.status().as_u16() {
        200 | 201 => Ok("accepted".into()),
        409 => Ok("duplicate".into()),
        s => {
            let e: ApiError = res.body_mut().read_json().unwrap_or_default();
            if (400..500).contains(&s) { Ok(format!("rejected: {}", e.error)) } else { bail!("server error {s}: {}", e.error) }
        }
    }
}

pub fn forget(yes: bool) -> Result<()> {
    let Some(ep) = endpoint() else { bail!("this build has no upload server configured") };
    let mut st = State::load();
    let Some(token) = st.token.clone() else {
        println!("Nothing to delete: this computer has never shared anything.");
        return Ok(());
    };
    if !(yes || ask("Delete everything this computer has shared?")?) {
        bail!("cancelled");
    }
    let mut res = agent().delete(format!("{}/v1/me", ep.base)).header("Authorization", format!("Bearer {token}")).call()?;
    if !res.status().is_success() {
        let e: ApiError = res.body_mut().read_json().unwrap_or_default();
        bail!("server refused ({}): {}", res.status(), e.error);
    }
    st.uploaded.clear();
    st.token = None;
    st.install_id = None;
    st.consent = false;
    st.save()?;
    println!("Deleted. Sharing is off until you upload again.");
    Ok(())
}
