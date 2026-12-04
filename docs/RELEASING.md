# Releasing

1. **Secrets** (repository settings → Secrets → Actions):
   - `VRF_SHARE_ENDPOINT`: the server's public URL, e.g. `https://vrf-share.example.com`
   - `VRF_SHARE_CLIENT_KEY`: same value as the server's `VRF_SHARE_CLIENT_KEY`
2. Bump `version` in the root `Cargo.toml` and merge it to `main`. The `auto-release` workflow
   tags `vX.Y.Z` and runs the `release` workflow, which builds Windows, Linux and macOS clients
   with the endpoint compiled in, attests them
   (`gh attestation verify <zip> --repo <owner>/vrf-share`), builds the server, and publishes a
   GitHub release with SHA256SUMS. Pushing a `vX.Y.Z` tag by hand still works too.

## After a game patch

vrfkit rejects game builds it hasn't verified, so new replays fail to parse ("no payload
transform is registered for replay branch …") until vrfkit supports the patch. Two ways out:

- **Wait for vrfkit.** The `vrfkit-bump` workflow below picks up its support and opens the PR.
- **Patch it here** when a fix exists before vrfkit has it (for example in
  [ValorantReplayParser](https://github.com/michel-giehl/ValorantReplayParser), which vrfkit
  derives from): add a patch in `patches/vrfkit` (see its README), check it on a replay from the
  new build, bump the version, merge. The bump workflow drops the patch once vrfkit has it.

The `vrfkit-bump` workflow checks vrfkit every 3 hours (or run it from the Actions tab). When
vrfkit supports a newer game build than the current pin, it opens a PR that:

- pins the newest vrfkit tag, or the exact vrfkit `main` commit when main supports a build that
  no tag does yet (vrfkit tags have followed main by 2–8 days). A later run moves the pin back to
  a tag once one covers the same builds;
- bumps the patch version, so merging it releases (above);
- reports whether clippy and the workspace tests passed. The PR is a draft if they failed.

Before merging, if you can, run the real-replay test on a replay from the new patch:
`VRF_SHARE_TEST_REPLAY=… cargo test --release -p vrf-share-core --test real_replay`. If a new
agent or map shipped, add it to `crates/core/src/names.rs` (from valorant-api.com).

Builds a patch in `patches/vrfkit` adds count as supported, so the workflow only replaces a
patched build with a vrfkit tag that has it, and then drops the patch (`apply --prune`). If a
patch no longer applies to the new pin, the PR is a draft and says so.

`scripts/vrfkit-bump.sh --check` prints the same decision locally; without `--check` it edits
`Cargo.toml` and `Cargo.lock` and re-applies the patches. `PARSER` follows the pin and the
patches by itself (`crates/core/build.rs`).

Repository settings:

- **Required:** Settings → Actions → General → "Allow GitHub Actions to create and approve pull
  requests".
- **Optional, secret `VRFKIT_BOT_TOKEN`:** a fine-grained token (or GitHub App token) with
  contents and pull-requests write on this repository. PRs opened with the default workflow
  token don't start the `ci` workflow; with this token they do.
- **Optional, variable `VRFKIT_AUTO_MERGE` = `true`:** merge the PR and release as soon as the
  workflow's own clippy and tests pass, with no human review. Fastest fix for players, but
  nothing then checks a real replay from the new patch before release.

## Windows code signing (recommended before a public launch)

Unsigned binaries trigger SmartScreen warnings, which stop most people who don't know you.
Free for open-source projects: SignPath Foundation. Paid and simple: Azure Trusted Signing. Add
the signing step after "Build" in `release.yml` for the Windows target.

## The client key is not a secret

Anyone can extract it from a release binary. It only keeps casual traffic out. The real defence
is server-side: per-install tokens, rate limits, and `vrf_share_bundle::check` on every bundle.
If abuse appears, rotate the key (older releases then stop uploading) and tighten the checks.
