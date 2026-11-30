# Releasing

1. **Secrets** (repository settings → Secrets → Actions):
   - `VRF_SHARE_ENDPOINT`: the server's public URL, e.g. `https://vrf-share.example.com`
   - `VRF_SHARE_CLIENT_KEY`: same value as the server's `VRF_SHARE_CLIENT_KEY`
2. Bump `version` in the root `Cargo.toml`, commit, tag `vX.Y.Z`, push the tag. The `release`
   workflow builds Windows, Linux and macOS clients with the endpoint compiled in, attests them
   (`gh attestation verify <zip> --repo <owner>/vrf-share`), builds the server, and publishes a
   GitHub release with SHA256SUMS.

## After a game patch

vrfkit rejects game builds it hasn't verified, so new replays fail to parse until vrfkit
supports the patch:

1. Bump the `vrfkit` tag in the root `Cargo.toml` and `PARSER` in `crates/core/src/lib.rs`.
2. Run the real-replay test on a fresh replay from the new patch:
   `VRF_SHARE_TEST_REPLAY=… cargo test --release -p vrf-share-core --test real_replay`
3. Release.

If a new agent or map shipped, add it to `crates/core/src/names.rs` (from valorant-api.com).

## Windows code signing (recommended before a public launch)

Unsigned binaries trigger SmartScreen warnings, which stop most people who don't know you.
Free for open-source projects: SignPath Foundation. Paid and simple: Azure Trusted Signing. Add
the signing step after "Build" in `release.yml` for the Windows target.

## The client key is not a secret

Anyone can extract it from a release binary. It only keeps casual traffic out. The real defence
is server-side: per-install tokens, rate limits, and `vrf_share_bundle::check` on every bundle.
If abuse appears, rotate the key (older releases then stop uploading) and tighten the checks.
