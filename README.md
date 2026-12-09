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

## Install

*Français plus bas : [Installation](#installation-fr).*

Releases: <https://github.com/SkyVence/vrf-share/releases/latest>. Each zip comes with a
`SHA256SUMS.txt` you can check it against.

### Windows

1. Download `vrf-share-<version>-x86_64-pc-windows-msvc.zip` and extract it.
2. Double-click `vrf-share-tray.exe` and choose **Install**. It installs for your Windows user
   only (no admin rights), adds a Start menu entry, starts with Windows and puts the `vrf-share`
   command on your PATH.
3. The vrf-share icon is in the notification area (click **^** next to the clock if you don't
   see it). Right-click it to open your latest match report or turn on sharing.

To uninstall: Settings > Apps > vrf-share, or right-click the icon > Settings > Uninstall.
Prefer not to install? Choose **Run without installing**, or use `vrf-share.exe` from a terminal.

### Linux

The Linux build is the `vrf-share` command (no tray icon). Point it at replays copied from a
Windows PC with `--dir`.

```
unzip vrf-share-<version>-x86_64-unknown-linux-gnu.zip -d vrf-share
install -m 755 vrf-share/vrf-share ~/.local/bin/   # ~/.local/bin must be on your PATH
vrf-share --help
```

To uninstall: `vrf-share forget` (optional, deletes what you shared), then
`rm ~/.local/bin/vrf-share`.

<a id="installation-fr"></a>
## Installation (français)

Téléchargements : <https://github.com/SkyVence/vrf-share/releases/latest>. Chaque zip est
accompagné d'un fichier `SHA256SUMS.txt` pour vérifier son intégrité.

### Windows

1. Téléchargez `vrf-share-<version>-x86_64-pc-windows-msvc.zip` et extrayez-le.
2. Double-cliquez sur `vrf-share-tray.exe` puis choisissez **Install**. L'installation se fait
   pour votre utilisateur Windows uniquement (pas besoin de droits administrateur) : elle ajoute
   une entrée au menu Démarrer, lance vrf-share au démarrage de Windows et ajoute la commande
   `vrf-share` au PATH.
3. L'icône vrf-share se trouve dans la zone de notification (cliquez sur **^** à côté de
   l'horloge si vous ne la voyez pas). Faites un clic droit dessus pour ouvrir le rapport de votre
   dernier match ou activer le partage.

Désinstallation : Paramètres > Applications > vrf-share, ou clic droit sur l'icône > Settings >
Uninstall. Pour ne rien installer, choisissez **Run without installing**, ou utilisez
`vrf-share.exe` depuis un terminal.

### Linux

La version Linux est la commande `vrf-share` (sans icône de notification). Utilisez `--dir` pour
lire des replays copiés depuis un PC Windows.

```
unzip vrf-share-<version>-x86_64-unknown-linux-gnu.zip -d vrf-share
install -m 755 vrf-share/vrf-share ~/.local/bin/   # ~/.local/bin doit être dans votre PATH
vrf-share --help
```

Désinstallation : `vrf-share forget` (facultatif, supprime ce que vous avez partagé), puis
`rm ~/.local/bin/vrf-share`.

## Use

In the game, open a match in your career and download its replay. Then:

```
vrf-share scan                  # list your replays
vrf-share report                # report for the newest replay; asks once which player you were
vrf-share report --me Jett      # or say which agent you played
vrf-share export <replay> -o x  # write the exact bundle `upload` would send
vrf-share upload                # share the newest replay (asks for consent the first time)
vrf-share upload --all          # share every replay not shared yet
vrf-share forget                # delete everything you have shared
```

On Windows, the tray icon's menu has two actions: open the report for your latest match, and
**Share competitive matches** (shares new ones by itself once on). Everything else (start with
Windows, automatic updates, replay folder, what is shared, delete shared data, uninstall) is
under **Settings**.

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
