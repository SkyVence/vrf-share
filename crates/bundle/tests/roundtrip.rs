use vrf_share_bundle::*;

fn sample() -> Bundle {
    let players = (0..10)
        .map(|i| Player {
            pid: format!("{:016x}", 0xabc0 + i),
            team: if i < 5 { "red".into() } else { "blue".into() },
            agent: "Jett".into(),
            rank_tier: Some(15),
        })
        .collect();
    let rounds = vec![Round {
        round: 0,
        start_ms: 0,
        buy_end_ms: Some(45_000),
        end_ms: Some(100_000),
        winner_team: Some("red".into()),
        winner_role: Some("attacker".into()),
        result: Some("elimination".into()),
        red_role: Some("attacker".into()),
    }];
    let movement = (0..2_000u32)
        .map(|i| Movement { round: 0, t_ms: i * 8, tick: i, p: (i % 10) as u8, x: i as f32, y: -(i as f32), z: 100.0, yaw: 90.0, ..Default::default() })
        .collect();
    Bundle {
        manifest: Manifest {
            format_version: FORMAT_VERSION,
            client_version: "0.1.0".into(),
            parser: "vrfkit-v0.7.0".into(),
            game_build: "release-13.10".into(),
            map: "Sunset".into(),
            mode: "Bomb".into(),
            queue: "competitive".into(),
            rounds: 1,
            duration_ms: 100_000,
        },
        players,
        rounds,
        movement,
        kills: vec![Kill { round: 0, t_ms: 60_000, killer: Some(0), victim: 7, weapon: "Vandal".into(), headshot: true, ..Default::default() }],
        damage: vec![Damage { round: 0, t_ms: 60_000, attacker: Some(0), victim: 7, damage: 160.0, bone: "Head".into(), weapon: "Vandal".into(), killed: true, wallbang: false }],
        casts: vec![Cast { id: 0, round: 0, t_ms: 50_000, p: 3, slot: 5, x: 1.0, y: 2.0, z: 3.0 }],
        cast_effects: vec![CastEffect { cast_id: 0, x: 10.0, y: 20.0, z: 30.0 }],
        equips: vec![Equip { round: 0, t_ms: 1_000, p: 0, item: "AssaultRifle_AK".into() }],
        economy: vec![Economy { round: 0, p: 0, money_start: Some(800), money_buy_end: Some(0) }],
        spike: vec![Spike { round: 0, t_ms: 80_000, event: "planted".into() }],
    }
}

#[test]
fn roundtrip_is_lossless_and_deterministic() {
    let b = sample();
    check(&b).unwrap();
    let tar = to_tar(&b).unwrap();
    assert_eq!(tar, to_tar(&b).unwrap(), "same bundle, same bytes");
    assert_eq!(from_tar(&tar).unwrap(), b);
}

#[test]
fn summary_counts() {
    let s = summarize(&sample());
    assert_eq!((s.rounds, s.red_wins, s.kills, s.headshot_kills, s.plants), (1, 1, 1, 1, 1));
    assert_eq!(s.players[0].kills, 1);
    assert_eq!(s.players[7].deaths, 1);
    assert_eq!(s.players[0].won, Some(true));
    assert_eq!(s.players[0].damage, 160.0);
}

#[test]
fn check_rejects_bad_bundles() {
    let mut b = sample();
    b.players[1].pid = b.players[0].pid.clone();
    assert!(check(&b).is_err(), "duplicate pid");

    let mut b = sample();
    b.players[0].agent = "my name is Bob, add me on discord!!".into();
    assert!(check(&b).is_err(), "free text");

    let mut b = sample();
    b.kills[0].victim = 10;
    assert!(check(&b).is_err(), "unknown player");

    let mut b = sample();
    b.movement[5].x = 1e9;
    assert!(check(&b).is_err(), "position out of bounds");

    let mut b = sample();
    b.players.pop();
    assert!(check(&b).is_err(), "9 players");
}

#[test]
fn from_tar_rejects_extra_files_and_versions() {
    let b = sample();
    let mut tar = tar::Builder::new(to_tar(&b).unwrap());
    // Appending after the end marker isn't read by tar readers; build a fresh archive instead.
    let mut ar = tar::Archive::new(&tar.get_ref()[..]);
    let mut out = tar::Builder::new(Vec::new());
    for e in ar.entries().unwrap() {
        let mut e = e.unwrap();
        let mut h = e.header().clone();
        let path = e.path().unwrap().into_owned();
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut e, &mut data).unwrap();
        out.append_data(&mut h, path, &data[..]).unwrap();
    }
    let mut h = tar::Header::new_gnu();
    h.set_size(5);
    h.set_cksum();
    out.append_data(&mut h, "names.txt", &b"hello"[..]).unwrap();
    let bad = out.into_inner().unwrap();
    assert!(matches!(from_tar(&bad), Err(BundleError::UnexpectedEntry(_))));
    tar.finish().ok();

    let mut b2 = sample();
    b2.manifest.format_version = 99;
    assert!(matches!(from_tar(&to_tar(&b2).unwrap()), Err(BundleError::Version(99))));
}
