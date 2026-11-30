//! SQLite storage: installs, uploads, and per-match aggregates for the public stats.
//! Bundles themselves are files in <data>/bundles/<upload id>.tar.

use std::path::Path;
use std::sync::Mutex;

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use vrf_share_bundle::MatchSummary;

pub struct Db(Mutex<Connection>);

pub enum Created {
    New(String),
    Duplicate,
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::Rng::fill(&mut rand::thread_rng(), &mut b[..]);
    hex::encode(b)
}

fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS installs (
    id TEXT PRIMARY KEY,
    token_hash TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS uploads (
    id TEXT PRIMARY KEY,
    install_id TEXT NOT NULL REFERENCES installs(id) ON DELETE CASCADE,
    fingerprint TEXT NOT NULL UNIQUE,
    state TEXT NOT NULL,              -- pending | accepted | rejected
    size INTEGER NOT NULL,
    error TEXT,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS matches (
    upload_id TEXT PRIMARY KEY REFERENCES uploads(id) ON DELETE CASCADE,
    map TEXT NOT NULL, mode TEXT NOT NULL, game_build TEXT NOT NULL,
    rounds INTEGER NOT NULL, duration_ms INTEGER NOT NULL,
    red_wins INTEGER NOT NULL, blue_wins INTEGER NOT NULL,
    attacker_round_wins INTEGER NOT NULL, defender_round_wins INTEGER NOT NULL,
    kills INTEGER NOT NULL, headshot_kills INTEGER NOT NULL, casts INTEGER NOT NULL,
    plants INTEGER NOT NULL, defuses INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS match_players (
    upload_id TEXT NOT NULL REFERENCES matches(upload_id) ON DELETE CASCADE,
    agent TEXT NOT NULL, team TEXT NOT NULL, rank_tier INTEGER,
    kills INTEGER NOT NULL, deaths INTEGER NOT NULL, headshot_kills INTEGER NOT NULL,
    damage REAL NOT NULL, won INTEGER
);
CREATE TABLE IF NOT EXISTS match_weapons (
    upload_id TEXT NOT NULL REFERENCES matches(upload_id) ON DELETE CASCADE,
    weapon TEXT NOT NULL, kills INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS match_results (
    upload_id TEXT NOT NULL REFERENCES matches(upload_id) ON DELETE CASCADE,
    result TEXT NOT NULL, n INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS match_players_upload ON match_players(upload_id);
CREATE INDEX IF NOT EXISTS uploads_install ON uploads(install_id);
";

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let c = Connection::open(path)?;
        c.execute_batch(SCHEMA)?;
        Ok(Db(Mutex::new(c)))
    }

    #[cfg(test)]
    pub fn memory() -> Result<Self> {
        let c = Connection::open_in_memory()?;
        c.execute_batch(SCHEMA)?;
        Ok(Db(Mutex::new(c)))
    }

    pub fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().expect("db lock")
    }

    pub fn register(&self) -> Result<(String, String)> {
        let id = random_hex(16);
        let token = random_hex(32);
        self.conn().execute(
            "INSERT INTO installs (id, token_hash, created_at) VALUES (?1, ?2, ?3)",
            params![id, token_hash(&token), now()],
        )?;
        Ok((id, token))
    }

    pub fn install_for_token(&self, token: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT id FROM installs WHERE token_hash = ?1", [token_hash(token)], |r| r.get(0))
            .optional()?)
    }

    /// A fingerprint already accepted or pending is a duplicate. A rejected one can be retried
    /// (a newer client may parse it correctly); its old row is replaced.
    pub fn create_upload(&self, install: &str, fingerprint: &str, size: u64) -> Result<Created> {
        let c = self.conn();
        let existing: Option<(String, String, String)> = c
            .query_row(
                "SELECT id, state, install_id FROM uploads WHERE fingerprint = ?1",
                [fingerprint],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        match existing {
            Some((id, state, owner)) if state == "pending" && owner == install => return Ok(Created::New(id)),
            Some((_, state, _)) if state != "rejected" => return Ok(Created::Duplicate),
            Some((id, _, _)) => drop(c.execute("DELETE FROM uploads WHERE id = ?1", [id])?),
            None => {}
        }
        let id = random_hex(16);
        c.execute(
            "INSERT INTO uploads (id, install_id, fingerprint, state, size, created_at) VALUES (?1, ?2, ?3, 'pending', ?4, ?5)",
            params![id, install, fingerprint, size as i64, now()],
        )?;
        Ok(Created::New(id))
    }

    pub fn pending_upload_owned(&self, id: &str, install: &str) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM uploads WHERE id = ?1 AND install_id = ?2 AND state = 'pending'",
                params![id, install],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn reject_upload(&self, id: &str, reason: &str) -> Result<()> {
        self.conn().execute("UPDATE uploads SET state = 'rejected', error = ?2 WHERE id = ?1", params![id, reason])?;
        Ok(())
    }

    pub fn accept_upload(&self, id: &str, s: &MatchSummary) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        tx.execute("UPDATE uploads SET state = 'accepted', error = NULL WHERE id = ?1", [id])?;
        tx.execute(
            "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                id, s.map, s.mode, s.game_build, s.rounds, s.duration_ms, s.red_wins, s.blue_wins,
                s.attacker_round_wins, s.defender_round_wins, s.kills, s.headshot_kills, s.casts,
                s.plants, s.defuses, now()
            ],
        )?;
        for p in &s.players {
            tx.execute(
                "INSERT INTO match_players VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id, p.agent, p.team, p.rank_tier, p.kills, p.deaths, p.headshot_kills, p.damage, p.won],
            )?;
        }
        for (w, n) in &s.weapon_kills {
            tx.execute("INSERT INTO match_weapons VALUES (?1, ?2, ?3)", params![id, w, n])?;
        }
        for (r, n) in &s.round_results {
            tx.execute("INSERT INTO match_results VALUES (?1, ?2, ?3)", params![id, r, n])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Delete an install and everything it uploaded; returns the upload ids (to remove files).
    pub fn forget(&self, install: &str) -> Result<Vec<String>> {
        let c = self.conn();
        let ids: Vec<String> = c
            .prepare("SELECT id FROM uploads WHERE install_id = ?1")?
            .query_map([install], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        c.execute("DELETE FROM installs WHERE id = ?1", [install])?; // cascades
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vrf_share_bundle::{MatchSummary, PlayerSummary};

    fn summary() -> MatchSummary {
        MatchSummary {
            map: "Sunset".into(),
            mode: "Bomb".into(),
            game_build: "release-13.10".into(),
            rounds: 19,
            red_wins: 13,
            blue_wins: 6,
            attacker_round_wins: 12,
            defender_round_wins: 7,
            kills: 150,
            headshot_kills: 50,
            weapon_kills: [("Vandal".to_string(), 64)].into(),
            round_results: [("elimination".to_string(), 15)].into(),
            players: (0..10)
                .map(|i| PlayerSummary { agent: format!("A{}", i % 3), team: if i < 5 { "red" } else { "blue" }.into(), kills: 15, deaths: 15, won: Some(i < 5), ..Default::default() })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn upload_lifecycle() {
        let db = Db::memory().unwrap();
        let (a, ta) = db.register().unwrap();
        let (b, _) = db.register().unwrap();
        assert_eq!(db.install_for_token(&ta).unwrap().as_deref(), Some(a.as_str()));
        assert_eq!(db.install_for_token("nope").unwrap(), None);

        let fp = "f".repeat(64);
        let Created::New(id) = db.create_upload(&a, &fp, 10).unwrap() else { panic!() };
        // Retrying a pending upload from the same install resumes it; anyone else is a duplicate.
        assert!(matches!(db.create_upload(&a, &fp, 10).unwrap(), Created::New(x) if x == id));
        assert!(matches!(db.create_upload(&b, &fp, 10).unwrap(), Created::Duplicate));
        assert!(db.pending_upload_owned(&id, &a).unwrap());
        assert!(!db.pending_upload_owned(&id, &b).unwrap());

        db.accept_upload(&id, &summary()).unwrap();
        assert!(!db.pending_upload_owned(&id, &a).unwrap());
        assert!(matches!(db.create_upload(&a, &fp, 10).unwrap(), Created::Duplicate));

        let s = crate::stats::compute(&db).unwrap();
        assert_eq!(s["matches"], 1);
        assert_eq!(s["kills"], 150);
        assert_eq!(s["agents"].as_array().unwrap().len(), 3);

        // A rejected fingerprint may be retried.
        let fp2 = "e".repeat(64);
        let Created::New(id2) = db.create_upload(&b, &fp2, 10).unwrap() else { panic!() };
        db.reject_upload(&id2, "bad").unwrap();
        assert!(matches!(db.create_upload(&b, &fp2, 10).unwrap(), Created::New(_)));

        // Forget removes the install, its uploads and its matches.
        assert_eq!(db.forget(&a).unwrap(), vec![id]);
        assert_eq!(crate::stats::compute(&db).unwrap()["matches"], 0);
        assert_eq!(db.install_for_token(&ta).unwrap(), None);
    }
}
