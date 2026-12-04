# Notice

vrf-share is licensed under the Apache License 2.0 (see LICENSE).

- Replay parsing: [vrfkit](https://github.com/yakisoba0728/vrfkit) (Apache-2.0), itself derived
  from [ValorantReplayParser](https://github.com/michel-giehl/ValorantReplayParser) (MIT).
  `vendor/vrfkit` holds vrfkit crates (Apache-2.0, their LICENSE and NOTICE included) with the
  patches in `patches/vrfkit` applied. The 13.11 payload transform constants come from
  ValorantReplayParser (MIT, Copyright (c) 2026 Michel Giehl).
- Agent, map and minimap-transform tables (`crates/core/src/names.rs`) come from the public
  [valorant-api.com](https://valorant-api.com) data.

vrf-share is not affiliated with, endorsed by, or approved by Riot Games. VALORANT is a trademark of
Riot Games, Inc. vrf-share contains no game art and only reads replay files players have downloaded.
