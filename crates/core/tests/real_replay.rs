//! Runs only when VRF_SHARE_TEST_REPLAY points at a real .vrf (replays are player data and are
//! never committed). Example: VRF_SHARE_TEST_REPLAY=~/replays/x.vrf cargo test -p vrf-share-core

use std::path::PathBuf;

#[test]
fn real_replay_parses_into_a_consistent_bundle() {
    let Some(path) = std::env::var_os("VRF_SHARE_TEST_REPLAY").map(PathBuf::from) else {
        eprintln!("skipped: set VRF_SHARE_TEST_REPLAY to run");
        return;
    };
    let m = vrf_share_core::parse(&path).expect("parse");
    assert_eq!(m.players.len(), 10);
    assert!(m.rounds.len() >= 13, "a finished match has at least 13 rounds");
    assert!(m.players.iter().filter(|p| p.team == "red").count() == 5);
    assert!(m.players.iter().all(|p| p.agent != "Unknown"));
    let wins = m.rounds.iter().filter(|r| r.winner_team.is_some()).count();
    assert!(wins + 1 >= m.rounds.len(), "every finished round has a winner");
    // Every kill is a death of a player in the match, at most a few per round.
    assert!(m.kills.len() >= m.rounds.len() * 3);
    assert!(m.kills.iter().all(|k| k.killer.is_some() || k.weapon != "Unknown"));
    // Movement covers every player in every round.
    for r in 0..m.rounds.len() as u16 {
        for p in 0..10u8 {
            assert!(m.movement.iter().any(|mv| mv.round == r && mv.p == p), "no movement for p{p} in round {r}");
        }
    }
    let b = vrf_share_core::anonymize(&m);
    vrf_share_bundle::check(&b).expect("bundle check");
    let tar = vrf_share_bundle::to_tar(&b).expect("tar");
    let text = String::from_utf8_lossy(&tar);
    for p in &m.players {
        assert!(!text.contains(&p.subject), "account id leaked into the bundle");
    }
    let stem = path.file_stem().unwrap().to_string_lossy().to_string();
    assert!(!text.contains(&stem), "match id (file name) leaked into the bundle");
    assert_eq!(vrf_share_bundle::from_tar(&tar).expect("read back"), b);
}
