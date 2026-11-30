//! Local state, in the user's data folder. Never uploaded.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The user accepted the sharing terms (`vrf-share privacy`).
    pub consent: bool,
    /// Random install id and token from the server's /v1/register.
    pub install_id: Option<String>,
    pub token: Option<String>,
    /// Replay file fingerprint -> "accepted" | "duplicate" | "rejected: …".
    pub uploaded: BTreeMap<String, String>,
    /// The player's own account id, for picking "me" in reports.
    pub me: Option<String>,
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
}
