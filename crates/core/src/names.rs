//! Display names for game ids. Agents and maps come from the public valorant-api.com tables
//! (2026-11-30). Update by hand when a new agent or map ships.

/// (character uuid, developer name, display name, role)
pub const AGENTS: &[(&str, &str, &str, &str)] = &[
    ("41fb69c1-4189-7b37-f117-bcaf1e96f1bf", "Rift", "Astra", "Controller"),
    ("5f8d3a7f-467b-97f3-062c-13acf203c006", "Breach", "Breach", "Initiator"),
    ("9f0d8ba9-4140-b941-57d3-a7ad57c6b417", "Sarge", "Brimstone", "Controller"),
    ("22697a3d-45bf-8dd7-4fec-84a9e28c69d7", "Deadeye", "Chamber", "Sentinel"),
    ("1dbf2edd-4729-0984-3115-daa5eed44993", "Smonk", "Clove", "Controller"),
    ("117ed9e3-49f3-6512-3ccf-0cada7e3823b", "Gumshoe", "Cypher", "Sentinel"),
    ("cc8b64c8-4b25-4ff9-6e7f-37b4da43d235", "Cable", "Deadlock", "Sentinel"),
    ("dade69b4-4f5a-8528-247b-219e5a1facd6", "BountyHunter", "Fade", "Initiator"),
    ("e370fa57-4757-3604-3648-499e1f642d3f", "Aggrobot", "Gekko", "Initiator"),
    ("95b78ed7-4637-86d9-7e41-71ba8c293152", "Mage", "Harbor", "Controller"),
    ("ddd5a15c-4fbe-42fa-3789-11a55ca5ee04", "Paprika", "Hush", "Duelist"),
    ("0e38b510-41a8-5780-5e8f-568b2a4f2d6c", "Sequoia", "Iso", "Duelist"),
    ("add6443a-41bd-e414-f6ad-e58d267f4e95", "Wushu", "Jett", "Duelist"),
    ("601dbbe7-43ce-be57-2a40-4abd24953621", "Grenadier", "KAY/O", "Initiator"),
    ("1e58de9c-4950-5125-93e9-a0aee9f98746", "Killjoy", "Killjoy", "Sentinel"),
    ("7c8a4701-4de6-9355-b254-e09bc2a34b72", "Iris", "Miks", "Controller"),
    ("bb2a4828-46eb-8cd1-e765-15848195d751", "Sprinter", "Neon", "Duelist"),
    ("8e253930-4c05-31dd-1b6c-968525494517", "Wraith", "Omen", "Controller"),
    ("eb93336a-449b-9c1b-0a54-a891f7921d69", "Phoenix", "Phoenix", "Duelist"),
    ("f94c3b30-42be-e959-889c-5aa313dba261", "Clay", "Raze", "Duelist"),
    ("a3bfb853-43b2-7238-a4f1-ad90e9e46bcc", "Vampire", "Reyna", "Duelist"),
    ("569fdd95-4d10-43ab-ca70-79becc718b46", "Thorne", "Sage", "Sentinel"),
    ("6f2a04ca-43e0-be17-7f36-b3908627744d", "Guide", "Skye", "Initiator"),
    ("320b2a48-4d9b-a075-30f1-1f93a9b638fa", "Hunter", "Sova", "Initiator"),
    ("b444168c-4e35-8076-db47-ef9bf368f384", "Cashew", "Tejo", "Initiator"),
    ("92eeef5d-43b5-1d4a-8d03-b3927a09034b", "Pine", "Veto", "Sentinel"),
    ("707eab51-4836-f488-046a-cda6bf494859", "Pandemic", "Viper", "Controller"),
    ("efba5359-4016-a1e5-7626-b1ae76895940", "Nox", "Vyse", "Sentinel"),
    ("df1cb487-4902-002e-5c17-d28e83e78588", "Terra", "Waylay", "Duelist"),
    ("7f94d92c-4234-0a36-9646-3a87eb8b5c89", "Stealth", "Yoru", "Duelist"),
];

/// (level path, display name, x multiplier, x add, y multiplier, y add) for the minimap transform
pub const MAPS: &[(&str, &str, f64, f64, f64, f64)] = &[
    ("/Game/Maps/Ascent/Ascent", "Ascent", 7e-05, 0.813895, -7e-05, 0.573242),
    ("/Game/Maps/Bonsai/Bonsai", "Split", 7.8e-05, 0.842188, -7.8e-05, 0.697578),
    ("/Game/Maps/Canyon/Canyon", "Fracture", 7.8e-05, 0.556952, -7.8e-05, 1.155886),
    ("/Game/Maps/Duality/Duality", "Bind", 5.9e-05, 0.576941, -5.9e-05, 0.967566),
    ("/Game/Maps/Foxtrot/Foxtrot", "Breeze", 7e-05, 0.465123, -7e-05, 0.833078),
    ("/Game/Maps/Infinity/Infinity", "Abyss", 8.1e-05, 0.5, -8.1e-05, 0.5),
    ("/Game/Maps/Jam/Jam", "Lotus", 7.2e-05, 0.454789, -7.2e-05, 0.917752),
    ("/Game/Maps/Juliett/Juliett", "Sunset", 7.8e-05, 0.5, -7.8e-05, 0.515625),
    ("/Game/Maps/Pitt/Pitt", "Pearl", 7.8e-05, 0.480469, -7.8e-05, 0.916016),
    ("/Game/Maps/Plummet/Plummet", "Summit", 7.5e-05, 0.047401, -7.5e-05, 0.978891),
    ("/Game/Maps/Port/Port", "Icebox", 7.2e-05, 0.460214, -7.2e-05, 0.304687),
    ("/Game/Maps/Rook/Rook", "Corrode", 7e-05, 0.526158, -7e-05, 0.5),
    ("/Game/Maps/Triad/Triad", "Haven", 7.5e-05, 1.09345, -7.5e-05, 0.642728),
];

/// Internal weapon names (from damage types and equippable classes) -> shop names.
/// `CompactPistol` and `BattleRifle` are the newest guns and their mapping is a best guess.
pub const WEAPONS: &[(&str, &str)] = &[
    ("BasePistol", "Classic"),
    ("Glock", "Classic"),
    ("SawedOffShotgun", "Shorty"),
    ("AutomaticPistol", "Frenzy"),
    ("LugerPistol", "Ghost"),
    ("Luger", "Ghost"),
    ("RevolverPistol", "Sheriff"),
    ("Revolver", "Sheriff"),
    ("CompactPistol", "Bandit"),
    ("Vector", "Stinger"),
    ("SubMachineGunVector", "Stinger"),
    ("SubMachineGun_MP5", "Spectre"),
    ("MP5", "Spectre"),
    ("PumpShotgun", "Bucky"),
    ("AutomaticShotgun", "Judge"),
    ("AssaultRifle_Burst", "Bulldog"),
    ("AssaultRifleBurst", "Bulldog"),
    ("DMR", "Guardian"),
    ("BattleRifle", "Warden"),
    ("AssaultRifle_ACR", "Phantom"),
    ("ACR", "Phantom"),
    ("AssaultRifle_AK", "Vandal"),
    ("AK", "Vandal"),
    ("LeverSniperRifle", "Marshal"),
    ("DS", "Outlaw"),
    ("DoubleSniper", "Outlaw"),
    ("BoltSniperRifle", "Operator"),
    ("BoltSniper", "Operator"),
    ("LightMachineGun", "Ares"),
    ("HeavyMachineGun", "Odin"),
    ("HeavyMachineGunPrimaryFire", "Odin"),
    ("Knife", "Melee"),
    ("Ability_Melee_Base", "Melee"),
    ("FallDamage", "Fall"),
    ("ObjectiveBombPlantExplosion", "Spike"),
    ("BombEquippable", "Spike"),
];

pub fn agent_by_uuid(uuid: &str) -> Option<&'static str> {
    let u = uuid.to_ascii_lowercase();
    AGENTS.iter().find(|a| a.0 == u).map(|a| a.2)
}

pub fn agent_by_codename(code: &str) -> Option<&'static str> {
    AGENTS.iter().find(|a| a.1 == code).map(|a| a.2)
}

pub fn map_name(level_path: &str) -> Option<&'static str> {
    MAPS.iter().find(|m| m.0 == level_path).map(|m| m.1)
}

/// `DmgType_AK_C` / `AssaultRifle_AK_C` / `/Game/.../AssaultRifle_AK.AssaultRifle_AK_C` -> `Vandal`.
/// Abilities become `Agent Codename_Slot_Name` (e.g. `Raze Clay_4_Projectile...`) so they stay
/// readable without a second table. Unknown names are returned cleaned but untranslated.
pub fn weapon_name(raw: &str) -> String {
    let mut s = raw.rsplit(['/', '.']).next().unwrap_or(raw);
    for pre in ["DmgType_", "DamageType_", "CompactDmgType"] {
        if let Some(r) = s.strip_prefix(pre) {
            s = r;
        }
    }
    let s = s.strip_suffix("_C").unwrap_or(s);
    if let Some(w) = WEAPONS.iter().find(|w| w.0 == s) {
        return w.1.to_string();
    }
    let ab = s.strip_prefix("Ability_").unwrap_or(s);
    if let Some((code, rest)) = ab.split_once('_')
        && let Some(agent) = agent_by_codename(code) {
            return format!("{agent} {rest}");
        }
    if s.is_empty() { "Unknown".into() } else { s.to_string() }
}

/// The rank for a competitive tier number (`CompetitiveTier` in the replay): 0 is unranked,
/// 3–5 Iron 1–3, three divisions per rank up to Immortal 3 (26), then Radiant (27). Tiers 1–2
/// aren't used by the game; they and anything above 27 come back as "Tier N".
pub fn rank_name(tier: i32) -> String {
    const RANKS: [&str; 8] = ["Iron", "Bronze", "Silver", "Gold", "Platinum", "Diamond", "Ascendant", "Immortal"];
    match tier {
        0 => "Unranked".into(),
        3..=26 => format!("{} {}", RANKS[(tier - 3) as usize / 3], (tier - 3) % 3 + 1),
        27 => "Radiant".into(),
        _ => format!("Tier {tier}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(weapon_name("DmgType_AK_C"), "Vandal");
        assert_eq!(weapon_name("/Game/Equippables/Guns/Rifles/AK/AssaultRifle_AK.AssaultRifle_AK_C"), "Vandal");
        assert_eq!(weapon_name("DmgType_Clay_X_Rocket_C"), "Raze X_Rocket");
        assert_eq!(weapon_name("Ability_Thorne_E_Wall_Fortifying_C"), "Sage E_Wall_Fortifying");
        assert_eq!(agent_by_uuid("ADD6443A-41BD-E414-F6AD-E58D267F4E95"), Some("Jett"));
        assert_eq!(map_name("/Game/Maps/Juliett/Juliett"), Some("Sunset"));
    }

    #[test]
    fn ranks() {
        let cases = [(0, "Unranked"), (3, "Iron 1"), (5, "Iron 3"), (6, "Bronze 1"), (19, "Diamond 2"),
            (20, "Diamond 3"), (21, "Ascendant 1"), (22, "Ascendant 2"), (24, "Immortal 1"),
            (26, "Immortal 3"), (27, "Radiant"), (1, "Tier 1"), (28, "Tier 28")];
        for (tier, name) in cases {
            assert_eq!(rank_name(tier), name);
        }
    }
}
