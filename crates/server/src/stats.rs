//! Public aggregate statistics over accepted matches, cached for a minute.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{Value, json};

use crate::db::Db;

const TTL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Cache(Mutex<Option<(Instant, String)>>);

impl Cache {
    pub fn invalidate(&self) {
        *self.0.lock().expect("stats lock") = None;
    }

    pub fn get(&self, db: &Db) -> Result<String> {
        if let Some((at, body)) = &*self.0.lock().expect("stats lock")
            && at.elapsed() < TTL {
                return Ok(body.clone());
            }
        let body = serde_json::to_string(&compute(db)?)?;
        *self.0.lock().expect("stats lock") = Some((Instant::now(), body.clone()));
        Ok(body)
    }
}

fn ratio(a: f64, b: f64) -> Value {
    if b > 0.0 { json!((a / b * 10_000.0).round() / 10_000.0) } else { Value::Null }
}

fn rows(db: &Db, sql: &str, f: impl Fn(&rusqlite::Row) -> rusqlite::Result<Value>) -> Result<Vec<Value>> {
    let c = db.conn();
    let mut st = c.prepare(sql)?;
    Ok(st.query_map([], |r| f(r))?.collect::<Result<_, _>>()?)
}

pub fn compute(db: &Db) -> Result<Value> {
    let (matches, rounds, kills, hs, atk, def, casts, plants, defuses, minutes): (i64, i64, i64, i64, i64, i64, i64, i64, i64, f64) =
        db.conn().query_row(
            "SELECT COUNT(*), COALESCE(SUM(rounds),0), COALESCE(SUM(kills),0), COALESCE(SUM(headshot_kills),0),
                    COALESCE(SUM(attacker_round_wins),0), COALESCE(SUM(defender_round_wins),0), COALESCE(SUM(casts),0),
                    COALESCE(SUM(plants),0), COALESCE(SUM(defuses),0), COALESCE(SUM(duration_ms),0) / 60000.0
             FROM matches",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)),
        )?;
    let m = matches as f64;

    let agents = rows(
        db,
        "SELECT agent, COUNT(*), COUNT(DISTINCT upload_id), SUM(won = 1), SUM(won IS NOT NULL), SUM(kills), SUM(deaths), SUM(damage)
         FROM match_players GROUP BY agent ORDER BY COUNT(*) DESC",
        |r| {
            let picks: i64 = r.get(1)?;
            let games: i64 = r.get(2)?;
            let (won, decided): (i64, i64) = (r.get(3)?, r.get(4)?);
            let (k, d): (i64, i64) = (r.get(5)?, r.get(6)?);
            let dmg: f64 = r.get(7)?;
            Ok(json!({
                "agent": r.get::<_, String>(0)?,
                "picks": picks,
                "pick_rate": ratio(games as f64, m),
                "win_rate": ratio(won as f64, decided as f64),
                "kd": ratio(k as f64, d as f64),
                "kills_per_match": ratio(k as f64, picks as f64),
                "damage_per_match": ratio(dmg, picks as f64),
            }))
        },
    )?;
    let maps = rows(
        db,
        "SELECT map, COUNT(*), SUM(attacker_round_wins), SUM(defender_round_wins), SUM(rounds) FROM matches GROUP BY map ORDER BY COUNT(*) DESC",
        |r| {
            let (a, d): (i64, i64) = (r.get(2)?, r.get(3)?);
            Ok(json!({
                "map": r.get::<_, String>(0)?,
                "matches": r.get::<_, i64>(1)?,
                "rounds": r.get::<_, i64>(4)?,
                "attacker_round_win_rate": ratio(a as f64, (a + d) as f64),
            }))
        },
    )?;
    let weapons = rows(
        db,
        "SELECT weapon, SUM(kills) AS n FROM match_weapons GROUP BY weapon ORDER BY n DESC LIMIT 40",
        |r| {
            let n: i64 = r.get(1)?;
            Ok(json!({ "weapon": r.get::<_, String>(0)?, "kills": n, "share": ratio(n as f64, kills as f64) }))
        },
    )?;
    let results = rows(db, "SELECT result, SUM(n) FROM match_results GROUP BY result ORDER BY SUM(n) DESC", |r| {
        Ok(json!({ "result": r.get::<_, String>(0)?, "rounds": r.get::<_, i64>(1)? }))
    })?;
    let builds = rows(db, "SELECT game_build, COUNT(*) FROM matches GROUP BY game_build ORDER BY game_build DESC", |r| {
        Ok(json!({ "game_build": r.get::<_, String>(0)?, "matches": r.get::<_, i64>(1)? }))
    })?;
    let modes = rows(db, "SELECT mode, COUNT(*) FROM matches GROUP BY mode ORDER BY COUNT(*) DESC", |r| {
        Ok(json!({ "mode": r.get::<_, String>(0)?, "matches": r.get::<_, i64>(1)? }))
    })?;
    let ranks = rows(
        db,
        "SELECT rank_tier, COUNT(*) FROM match_players WHERE rank_tier IS NOT NULL GROUP BY rank_tier ORDER BY rank_tier",
        |r| Ok(json!({ "tier": r.get::<_, i64>(0)?, "players": r.get::<_, i64>(1)? })),
    )?;

    Ok(json!({
        "generated_at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        "matches": matches,
        "rounds": rounds,
        "player_matches": matches * 10,
        "hours_of_play": (minutes / 60.0 * 10.0).round() / 10.0,
        "kills": kills,
        "headshot_kill_rate": ratio(hs as f64, kills as f64),
        "ability_casts": casts,
        "plants": plants,
        "defuses": defuses,
        "attacker_round_win_rate": ratio(atk as f64, (atk + def) as f64),
        "avg_rounds_per_match": ratio(rounds as f64, m),
        "agents": agents,
        "maps": maps,
        "weapons": weapons,
        "round_results": results,
        "modes": modes,
        "game_builds": builds,
        "rank_tiers": ranks,
    }))
}
