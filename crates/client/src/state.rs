//! Local state, in the user's data folder. Never uploaded.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The user accepted the sharing terms (`PRIVACY`).
    pub consent: bool,
    /// Tray: share new competitive replays as they appear.
    pub auto_share: bool,
    /// Install updates from GitHub releases without asking (tray) / say so (CLI).
    pub auto_update: bool,
    /// Random install id and token from the server's /v1/register.
    pub install_id: Option<String>,
    pub token: Option<String>,
    /// Replay file fingerprint -> "accepted" | "duplicate" | "skipped: …" | "rejected: …".
    pub uploaded: BTreeMap<String, String>,
    /// The player's own account id, for picking "me" in reports.
    pub me: Option<String>,
    /// Unix seconds of the last update check.
    pub last_update_check: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            consent: false,
            auto_share: false,
            auto_update: true,
            install_id: None,
            token: None,
            uploaded: BTreeMap::new(),
            me: None,
            last_update_check: 0,
        }
    }
}

impl State {
    pub fn dir() -> PathBuf {
        if let Some(d) = std::env::var_os("VRF_SHARE_HOME") {
            return PathBuf::from(d);
        }
        dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("vrf-share")
    }

    fn file() -> PathBuf {
        Self::dir().join("state.json")
    }

    pub fn load() -> Self {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        std::fs::create_dir_all(Self::dir())?;
        let tmp = Self::file().with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, Self::file())?;
        Ok(())
    }

    /// Replays this install has finished with (shared, already on the server, or skipped).
    pub fn done(&self, fingerprint: &str) -> bool {
        self.uploaded.get(fingerprint).is_some_and(|s| s == "accepted" || s == "duplicate" || s.starts_with("skipped"))
    }

    pub fn shared_count(&self) -> usize {
        self.uploaded.values().filter(|s| *s == "accepted").count()
    }
}
