# vrf-share

Turn your VALORANT replays into a private match report, and, if you want, share anonymous
gameplay data to help train models of how players move and fight.

- **Reads replay files only.** It opens the `.vrf` files the game saves when you download a replay.
  It never touches the game, its memory or its network traffic, and the game doesn't need to be
  running.
- **Your report stays on your computer.** `vrf-share report` writes one HTML file: scoreboard,
  every round on a map, your duels, where your abilities landed, your credits.
- **Only competitive matches are shared.** Unrated, Swiftplay, Deathmatch, customs and other
  modes are skipped (reports still work for them).
- **Sharing is opt-in and anonymous.** Bundles carry no names, account ids, match id or dates.
  Each player gets a random id that changes in every bundle. Run `vrf-share privacy` for the
  full list, or `vrf-share export` to look at a bundle before sending anything.
- **Public numbers:** aggregate stats from all shared matches (agent pick and win rates, maps,
  weapons, …) are on the project's stats page and at `/v1/stats`.

Not affiliated with or endorsed by Riot Games.

## Use

Download the latest release for your system from the Releases page (Windows, Linux, macOS). In
the game, open a match in your career and download its replay. Then:

```
vrf-share scan                  # list your replays
vrf-share report                # report for the newest replay; asks once which player you were
vrf-share report --me Jett      # or say which agent you played
vrf-share export <replay> -o x  # write the exact bundle `upload` would send
vrf-share upload                # share the newest replay (asks for consent the first time)
vrf-share upload --all          # share every replay not shared yet
vrf-share forget                # delete everything you have shared
```

On Windows the zip also has `vrf-share-tray.exe`: an icon in the notification area that opens
the report for your latest match, and, once you turn it on, shares new competitive matches by
itself. It can start with Windows and installs updates by itself (both can be turned off).

Official builds check GitHub for a new release once a day. `vrf-share update` installs it after
checking its SHA-256 against the release's `SHA256SUMS.txt`.

Replays live in `%LOCALAPPDATA%\VALORANT\Saved\Demos`; pass `--dir` for another folder. Replays
stop working after a game patch, so share soon after playing. After a patch, vrf-share needs an
update before it can read the new replays.

## What's in a bundle

`players`, `rounds`, `movement` (128 Hz server ticks: position, view angles, velocity), `kills`,
`damage`, `casts` and `cast_effects` (where abilities landed), `equips`, `economy`, `spike`, plus
a `manifest.json` with map, mode and game build. Details: [DESIGN.md](DESIGN.md) §3 and
`crates/bundle/src/lib.rs`.

## Build from source

Rust 1.86+.

```
cargo build --release -p vrf-share-cli      # the client: report and export work, upload doesn't
cargo build --release -p vrf-share-server   # the API, see docs/SERVER.md
cargo test --workspace
VRF_SHARE_TEST_REPLAY=path/to/match.vrf cargo test --release -p vrf-share-core --test real_replay
```

Uploads only work in official release builds, which have the server address compiled in
(docs/RELEASING.md). Never commit replays or bundles: they are player data.

| Crate | What it does |
|---|---|
| `crates/bundle` | Bundle tables, tar/Parquet format, plausibility checks, per-match summary |
| `crates/core` | `.vrf` → match model (via vrfkit) → anonymous bundle |
| `crates/report` | The local HTML report |
| `crates/client` | Local state, upload client, self-update (shared by the CLI and tray) |
| `crates/cli` | The `vrf-share` command |
| `crates/tray` | The Windows tray app |
| `crates/server` | Upload API, SQLite storage, public stats |
