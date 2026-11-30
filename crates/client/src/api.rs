//! Upload to the vrf-share API (DESIGN.md §2.4).
//!
//! The endpoint and client key are compiled in by the official release workflow from repository
//! secrets. Builds from source have neither, so they can report and export but not upload. Debug
//! builds also read `VRF_SHARE_ENDPOINT` / `VRF_SHARE_CLIENT_KEY` at run time, for local testing.
//!
//! The client key is not a secret once a binary ships; it only keeps casual traffic out. The
//! server re-checks every bundle (see `vrf_share_bundle::check`).

use std::path::Path;

use anyhow::{Result, bail};
use serde::Deserialize;
use vrf_share_core as core;

use crate::state::State;

pub struct Endpoint {
    pub base: String,
    pub key: String,
}

pub fn endpoint() -> Option<Endpoint> {
    if let (Some(base), Some(key)) = (option_env!("VRF_SHARE_ENDPOINT"), option_env!("VRF_SHARE_CLIENT_KEY")) {
        return Some(Endpoint { base: base.trim_end_matches('/').into(), key: key.into() });
    }
    if cfg!(debug_assertions) {
        let base = std::env::var("VRF_SHARE_ENDPOINT").ok()?;
        let key = std::env::var("VRF_SHARE_CLIENT_KEY").unwrap_or_default();
        return Some(Endpoint { base: base.trim_end_matches('/').into(), key });
    }
    None
}

pub(crate) fn http() -> ureq::Agent {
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

/// What happened to one replay.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Accepted,
    /// The server already has this file.
    Duplicate,
    /// Not shared on purpose (not a competitive match, or already done).
    Skipped(String),
    /// The server refused it; not retried.
    Rejected(String),
    /// Network or local error; retried next time.
    Failed(String),
}

impl Outcome {
    pub fn label(&self) -> String {
        match self {
            Outcome::Accepted => "accepted".into(),
            Outcome::Duplicate => "duplicate".into(),
            Outcome::Skipped(r) => format!("skipped: {r}"),
            Outcome::Rejected(r) => format!("rejected: {r}"),
            Outcome::Failed(r) => format!("failed: {r}"),
        }
    }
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

/// Share one replay. Requires `st.consent`. Records the outcome in `st` (except retryable
/// failures) and saves it.
pub fn share(path: &Path, st: &mut State) -> Outcome {
    let outcome = share_inner(path, st).unwrap_or_else(|e| Outcome::Failed(format!("{e:#}")));
    if !matches!(outcome, Outcome::Failed(_))
        && let Ok(fp) = core::fingerprint(path)
    {
        st.uploaded.insert(fp, outcome.label());
        let _ = st.save();
    }
    outcome
}

fn share_inner(path: &Path, st: &mut State) -> Result<Outcome> {
    let Some(ep) = endpoint() else {
        bail!("this build can't upload: uploads only work in the official release from GitHub");
    };
    if !st.consent {
        bail!("sharing hasn't been turned on (consent not given)");
    }
    let fp = core::fingerprint(path)?;
    if st.done(&fp) {
        return Ok(Outcome::Skipped("already done".into()));
    }
    let m = match core::parse(path) {
        Ok(m) => m,
        // A replay from an unsupported mode or patch: nothing to retry until an update.
        Err(core::ParseError::Unsupported(r)) => return Ok(Outcome::Skipped(r)),
        Err(e) => return Err(e.into()),
    };
    let queue = core::classify(&m);
    if queue != core::Queue::Competitive {
        return Ok(Outcome::Skipped(format!("{} match, only competitive matches are shared", queue.as_str())));
    }
    let b = core::anonymize(&m);
    vrf_share_bundle::check(&b)?;
    let tar = vrf_share_bundle::to_tar(&b)?;

    let http = http();
    let token = ensure_registered(&ep, &http, st)?;
    let auth = format!("Bearer {token}");
    let meta = serde_json::json!({
        "fingerprint": fp,
        "size": tar.len(),
        "format_version": vrf_share_bundle::FORMAT_VERSION,
        "client_version": env!("CARGO_PKG_VERSION"),
    });
    let mut res = http.post(format!("{}/v1/uploads", ep.base)).header("Authorization", &auth).send_json(&meta)?;
    match res.status().as_u16() {
        409 => return Ok(Outcome::Duplicate),
        200 | 201 => {}
        s => return refused(s, res.body_mut().read_json().unwrap_or_default()),
    }
    let c: Created = res.body_mut().read_json()?;
    let mut res = http
        .put(format!("{}/v1/uploads/{}", ep.base, c.upload_id))
        .header("Authorization", &auth)
        .header("Content-Type", "application/x-tar")
        .send(&tar[..])?;
    match res.status().as_u16() {
        200 | 201 => Ok(Outcome::Accepted),
        409 => Ok(Outcome::Duplicate),
        s => refused(s, res.body_mut().read_json().unwrap_or_default()),
    }
}

fn refused(status: u16, e: ApiError) -> Result<Outcome> {
    if status == 401 {
        bail!("the server doesn't know this install any more: run `vrf-share forget`, then share again");
    }
    if (400..500).contains(&status) && status != 429 {
        return Ok(Outcome::Rejected(e.error));
    }
    bail!("server error {status}: {}", e.error)
}

/// Delete everything this install shared, then reset local sharing state.
pub fn forget(st: &mut State) -> Result<()> {
    let Some(ep) = endpoint() else { bail!("this build has no upload server configured") };
    if let Some(token) = st.token.clone() {
        let mut res = http().delete(format!("{}/v1/me", ep.base)).header("Authorization", format!("Bearer {token}")).call()?;
        if !res.status().is_success() && res.status().as_u16() != 401 {
            let e: ApiError = res.body_mut().read_json().unwrap_or_default();
            bail!("server refused ({}): {}", res.status(), e.error);
        }
    }
    st.uploaded.clear();
    st.token = None;
    st.install_id = None;
    st.consent = false;
    st.auto_share = false;
    st.save()
}
