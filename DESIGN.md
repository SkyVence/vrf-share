# vrf-share — design

Status, 2026-11-30: CLI (`scan`, `report`, `export`, `upload`, `status`, `forget`, `privacy`), bundle
format v1, server with public stats, CI and release workflows are built and tested on real
replays (§7). Not built yet: the tray app, Windows code signing, a deployed server.

vrf-share reads VALORANT replay files (`.vrf`) that a player has already downloaded and does two things:

1. **Report:** builds a match report for the player, on their own PC. Nobody else sees it.
2. **Share (opt-in):** uploads an anonymous gameplay bundle (movement, kills, abilities, …) to train
   position and duel models.

It reads files on disk and nothing else. It never touches the game process, its memory or its
network traffic, and it doesn't need the game to be running. Parsing uses
[vrfkit](https://github.com/yakisoba0728/vrfkit) (Apache-2.0), pinned to a release tag.

Not affiliated with or endorsed by Riot Games.

## 1. Principles

- **Nothing identifying leaves the PC.** Upload bundles carry no account IDs, names, match ID,
  skins, dates or free text. Each player gets a pseudonym that is the same throughout one game
  but different in every bundle, so the same person can't be linked across replay files.
- **Fields are listed, not filtered.** The uploader builds its tables from a fixed list of fields.
  Anything vrfkit adds later is left out until someone adds it to the list on purpose.
- **What you see is what's sent.** `vrf-share export` writes the exact bundle to a folder so anyone
  can open it before uploading.
- **Reports are made locally.** The player's report is made on their PC from the full parse, so it
  can name them and their teammates. None of it is uploaded, and the server never makes reports.
- **Uploads are opt-in.** The first upload asks for consent, and each install can delete everything
  it has uploaded.

## 2. Components

```
vrf-share/                     (public, Apache-2.0)
├─ crates/core     library: find → parse → match model → bundle / report
├─ crates/cli      `vrf-share` binary
├─ crates/report   static HTML report (one file, no network)
├─ crates/server   upload API (axum + SQLite + file store), hosted by the maintainer
└─ crates/tray     phase 3: folder watcher, consent screen, queue, self-update
```

Build order: **CLI (core, report, export) → API (server, upload) → tray.**

### 2.1 core

1. **Find** replays: `%LOCALAPPDATA%\VALORANT\Saved\Demos\*.vrf` by default, or any path given.
   Confirm the folder on a real install.
2. **Parse** with vrfkit's `ReplayReader`. If the game build isn't supported, report it clearly and
   tell the player to update.
3. **Match model:** an internal, fully identified view of the match: players with their real
   account ID and display name, rounds, movement, kills, casts, utility objects and economy. The
   report uses this view. It is never uploaded.
4. **Anonymise:** build a `Bundle` from the match model, keeping only the fields listed in §3.
   Each account ID becomes `pid = HMAC-SHA256(salt, account_id)` truncated to 16 hex digits, where
   `salt` is 32 random bytes drawn fresh for every bundle and never stored or sent. A player keeps
   one pid within a game, so every table joins on it. The same player in two replays gets two
   unrelated pids, and not even the uploader can link them afterwards.
5. **Fingerprint:** SHA-256 of the replay file's bytes, so each file is uploaded only once. The
   CLI keeps a local list of fingerprints it has uploaded, and the server answers 409 for a
   fingerprint it already has (this covers reinstalls). Two players' copies of the same match are
   probably different files and would both be uploaded; the server can flag those later by
   comparing contents, without the client sending anything extra.

### 2.2 cli

```
vrf-share scan                     list replays: map, build, supported?, already shared?
vrf-share report [REPLAY]          write report.html for the latest (or given) replay, open it
vrf-share export REPLAY -o DIR     write the upload bundle locally, for inspection
vrf-share upload [REPLAY|--all]    release builds only; asks for consent the first time
vrf-share status                   uploads done, queued and rejected
vrf-share forget                   delete everything this install uploaded (server-side)
```

The report needs to know which player is "me". The replay can't tell us: it is recorded on the
server and carries every player's owner-only data (spike, §6). So the player picks their agent
once, and the CLI remembers their account ID **in a local config file only**.

### 2.3 report

A single self-contained `report.html` (inline CSS, JS and SVG, no network requests), made by static
analysis of the match model:

- Per-round minimap: the player's path, their deaths and kills, and teammates and enemies as
  faint trails.
- Heatmaps of time spent per map zone, by side.
- Duels: who won, distance, who saw whom first (from yaw), whether the player had support.
- Utility: casts per round, where they landed, unused utility at death.
- Economy: buys, saves, value lost at death.

The report contains no ML model and no data from other matches, so it ships with the open-source
tool as-is.

### 2.4 server (API)

Hosted by the maintainer. The code is public; the endpoint and key aren't.

```
POST   /v1/register          → { install_id, token }      (random; no personal data)
POST   /v1/uploads           { fingerprint, sizes, versions } → 201 upload_id | 409 duplicate
PUT    /v1/uploads/{id}      bundle (tar of Parquet + manifest), size-capped
DELETE /v1/me                deletes every bundle from this install
GET    /v1/health            format version and minimum client
GET    /v1/stats             public: matches, rounds, kills, agent pick/win rates, maps, weapons, …
GET    /                     public stats page
```

Uploads from one install can be grouped on the server (that's how `forget` works). That links
matches to the same uploader, but not to a person, and not to a pid inside the bundles.

Server-side checks on every bundle:

- The schema matches §3 exactly. Any unknown table or column means reject.
- The data is physically possible: 10 players, speeds a player can actually reach, round times in
  range, positions inside the map's bounds.
- Duplicates: the same file fingerprint gets 409. Copies of the same match from different players
  are probably different files; they can be found offline by comparing contents (map, round
  ticks, deaths). Not built yet.
- Rate limits per token and per IP. No logs of IPs beyond what rate limiting needs.

Storage stays outside every git repo, as the project's data rules require.

### 2.5 Release builds and the API key

- `VRF_SHARE_ENDPOINT` and `VRF_SHARE_CLIENT_KEY` come in through `option_env!` at compile time,
  only in the GitHub Actions release workflow (repo secrets). Builds from source have upload
  disabled; `report` and `export` work everywhere.
- **Limit:** a key in a public binary can be extracted. It stops casual misuse; it isn't
  authentication. The server-side checks in §2.4 are the real defence against bad data.
- **Provenance:**
  - GitHub artifact attestations prove each binary was built from a tagged commit.
  - Windows binaries are code-signed (SignPath or Azure Trusted Signing), so strangers don't hit
    an "unknown publisher" wall.
- **Updates:** compare against the latest GitHub release and the server's minimum supported build.
  Every game patch needs a vrfkit bump and a new release, because vrfkit rejects builds it hasn't
  verified. The `vrfkit-bump` workflow opens that PR when vrfkit supports a new build (a tag, or
  a main commit before the tag exists), and merging a version bump releases
  (docs/RELEASING.md). When a fix exists before vrfkit has it, `patches/vrfkit` carries it as a
  versioned patch on the pin until vrfkit catches up.

## 3. Bundle format v1

`bundle.tar` = `manifest.json` + one zstd Parquet file per table (floats byte-split, integers
delta-encoded: about 9–15 MB per match). Times are milliseconds since the replay started; `tick`
is vrfkit's 128 Hz server tick. Units are world units (cm). Every table refers to players by `p`,
the row index in `players`. The source of truth is `crates/bundle/src/lib.rs`.

| Table | Columns |
|---|---|
| `manifest.json` | format version, client version, parser, game build, map, mode, rounds, duration |
| `players` | pid (per-game pseudonym), team (red/blue), agent, rank tier |
| `rounds` | round, start (buy phase), buy end, end, winner team, winner role, result, red's role |
| `movement` | round, t_ms, tick, p, x, y, z, yaw, pitch, vx, vy, vz (unchanged samples dropped; sorted by round, p, time) |
| `kills` | round, t_ms, killer, victim, weapon, killer and victim position, headshot, wallbang |
| `damage` | round, t_ms, attacker, victim, damage, bone, weapon, killed, wallbang |
| `casts` | id, round, t_ms, p, slot, cast position |
| `cast_effects` | cast id, x, y, z (where the ability landed or took effect) |
| `equips` | round, t_ms, p, item class (weapon, ability, spike) |
| `economy` | round, p, credits at round start, credits at buy end |
| `spike` | round, t_ms, event (planted / defused / exploded) |

Notes:
- Ability `slot` 3, 4, 5 match the C, Q and E abilities (checked against equipped ability
  classes); 9 is probably the ultimate (unconfirmed).
- `pitch` and `yaw` are degrees in 0–360 as the game sends them.
- The replay doesn't say who planted or defused; the planter can be inferred from positions.
- No `health` table: damage events carry the same information.
- The file fingerprint is sent in the upload request, not stored in the bundle.

Never included: account IDs (raw, or hashed with any stable key), profile names, match ID, party
information, skins, sprays, charms, title cards, chat, timestamps, region or server. The replay
**file name is the match ID** (and so is the header's friendly name), so neither ever goes into a
bundle or a request. The header's `timestamp_ticks` is the recording date, so it's dropped as well.
`ProfileName` turned out to be the crosshair profile's name: free text, dropped. The checks
reject any text column that isn't a plain game identifier.

## 4. Legal and privacy notes (not legal advice)

- The uploader consents. The other nine players in the replay don't, which is why the bundle
  carries only per-game pseudonyms from a salt that is thrown away. A stable hash would still
  count as personal data under GDPR; a pid that can't be linked to anything outside its own game
  is much closer to anonymous.
- Consent screen and privacy page: what is collected, why (model training), that nothing is ever
  published, and how to delete it (`forget`).
- Check Riot's developer and community-tool policies before a public launch. Reading local
  files is fine; memory readers and anything near Vanguard stay out of scope.
- Check the licence of every bundled dependency before a release (vrfkit Apache-2.0, `oozextract`,
  `zstd`).

## 5. First steps

1. **Spike:** build vrfkit v0.7.0 and parse one current-patch replay. Confirm movement, kills,
   casts, utility and economy are typed; measure the bundle size at 128 Hz; find whether the
   replay's owner is identifiable.
2. core + `export` + the field list, with tests on a fixture replay (kept out of git if it is
   real data).
3. `report`.
4. server + `upload` + `forget`, then the release workflow with secrets, attestations and signing.
5. tray.

## 6. Spike results (2026-11-30)

vrfkit v0.7.0 (`fb63d54`), built with stable Rust 1.98 (the pinned 1.86 isn't needed), on three of
the maintainer's replays: two on build 13.06 (23 and 37 min) and one on 13.10 (30 min, Sunset).

- **Speed:** `vrfkit export` takes about 1 s per replay and about 70 MB of RAM.
- **Movement:** all 10 players are present, with position, yaw, pitch and velocity on vrfkit's
  128 Hz tick. That's about 112 rows per second per player once gaps are counted, and 34 % of rows
  repeat the previous position. `MainIdentityTimeline` links 1.82 M of 1.96 M rows to a player body.
  The other 63 movement "characters" are clones, decoys and similar; they're out of v1.
- **Size:** full vrfkit movement for a 30-minute match is 20.6 MB of Parquet, and all tables
  together come to 34 MB. With only the listed columns, repeated rows dropped and float32 values,
  a bundle should be about 10 MB. **Keep 128 Hz.**
- **Events on 13.10:** 19 round starts, 150 character deaths, 15 plants, 4 defuses, 1 explosion,
  77 phase observations. The block check passed.
- **What the field tables have** (rows in the 13.10 replay):
  - Damage: `MulticastNotifyDamage_{Point,Base}`, 1,402 events. They carry `DamageTaken`,
    `bDamageKilledTarget`, `KillCreditPlayerState`, `DamagerPlayerState`, `EquippableUsed`,
    `DamagedBone`, impact location and wall penetration. That is enough for kills (killer, victim,
    weapon, headshot) and damage.
  - Casts: `AbilityCastsThisRound`, 1,104 snapshots. They carry slot, cast time, `CastLocation` and
    **`EffectLocations`, the landing points**, which the VOD pipeline can only estimate.
  - Economy: `Money` (943 rows), `StartOfRoundMoney` and `TotalMoneyGranted`; held weapon from
    `AresInventory.NewCurrentEquippable` (4.7 k rows).
  - Map zone: `CalloutRegionTrackingComponent.CurrentRegion` (2 k rows), useful for the report.
- **Identifying data in the file:**
  - `subject` (account ID) on every player.
  - `ProfileName` (12 distinct strings).
  - `playerLoadouts` (skins, sprays, charms, 240 kB of JSON) and `PersonalizationComponent`.
  - `TrackedRewards` (battle-pass names).
  - Header: friendly name = file name = match ID, and the recording date.
  - The listed-fields rule in §1 drops all of these by construction.
- **Owner:** `OwnerExclusivePlayerInfo` appears on 20 actors (all players), so the replay doesn't
  say who downloaded it.

Still open: whether two players' replays of the same match are byte-identical (the server would then
catch the second copy for free); the Demos folder on a real install; vrfkit support for builds after
13.10.

## 7. Build results (2026-11-30)

On the three spike replays (Ascent and Abyss on 13.06, Sunset on 13.10):

- `export` takes 2–2.5 s and about 300 MB of RAM per replay; bundles are 9.3, 15.2 and 13.3 MB.
- Sunset: 19 rounds, 13–6, 150 kills (= 150 deaths), every kill has a killer and a victim
  position, 970 casts with 1,134 landing points, credits per round match the buy phase.
- The real-replay test (`crates/core/tests/real_replay.rs`) passes on all three. It checks 10
  players, a winner per round, movement for every player in every round, and that no account
  id or file name (match id) appears anywhere in the bundle bytes.
- End to end against a local server: 3 uploads accepted, a second run skips them, a wrong client
  key is refused, a junk body is rejected with a reason, `forget` removes every match and file,
  and `/v1/stats` updates.
- Falls into the void on Abyss produced positions far off the map and speeds above 5,000 u/s;
  such samples are dropped in extraction, and the speed limit is 12,000 u/s.

## 8. Queue filter, updater, tray (2026-11-30)

- **Queue.** Replays have no queue field. `core::classify` guesses: not Bomb mode or not 10
  players → `other`; fewer than 6 players with a rank tier → `unrated`; 25+ rounds ending on a
  1-round margin (overtime with no win-by-two) → `unrated`; otherwise `competitive`. The
  manifest carries `queue`; the client skips non-competitive matches and the server refuses
  queues outside `VRF_SHARE_QUEUES` (default `competitive`). **Unverified:** all three sample
  replays are competitive. An unrated, Swiftplay and custom replay are needed to check that
  unrated games really lack rank tiers.
- **Updater** (`crates/client/src/update.rs`). Latest GitHub release → asset
  `vrf-share-<tag>-<target>.zip` → SHA-256 checked against `SHA256SUMS.txt` → `self-replace`,
  plus any sibling vrf-share executables in the same folder. The CLI mentions updates once a
  day; the tray installs them when "Install updates automatically" is on (default) and
  restarts. Needs the repository public (unauthenticated API); until then checks fail quietly.
- **Tray** (`crates/tray`, Windows only). tao event loop + tray-icon menu; a worker thread
  rescans the Demos folder every 60 s, shares settled replays (older than 30 s) when automatic
  sharing is on, checks for updates daily and builds reports. One instance per user via a lock
  file. "Start with Windows" writes `HKCU\…\Run\vrf-share`.
