# Patches on vrfkit

When a game patch ships and vrfkit doesn't read it yet, vrf-share can carry the fix itself
instead of waiting. The fix is a patch here, applied on top of the vrfkit pin in the root
`Cargo.toml`, and dropped again once vrfkit has it.

- `series` lists the patches, applied in order. Each one is a `git format-patch` file made
  against the pinned vrfkit, with its source and how it was checked in the commit message.
- `scripts/vrfkit-patch.sh apply` clones the pin, applies the series, and writes the crates the
  patches touch to `vendor/vrfkit/<crate>` with standalone manifests. It also writes the
  `[patch]` block at the end of the root `Cargo.toml` that builds those crates in place of the
  git ones. Every other vrfkit crate still comes from the pinned git source.
- `vendor/vrfkit` is generated: don't edit it. CI runs `scripts/vrfkit-patch.sh check`, which
  fails if it isn't exactly the pin plus the patches.
- Bundles name the parser as `vrfkit-<pin>-patched.<hash of the patches>`
  (`crates/core/build.rs`), so data read by a patched build can be told apart.

## Add or change a patch

```bash
scripts/vrfkit-patch.sh edit    # .vrfkit-work/: the pin, with each patch as a commit
# change files in .vrfkit-work and commit (or amend, reorder, drop commits)
scripts/vrfkit-patch.sh save    # commits → patches/vrfkit/*.patch + series, then apply
```

Put the evidence in the commit message: where the fix comes from, and what you ran to check it
(for a new game build, `vrfkit validate` and the real-replay test on a replay from that build).
Bump `version` in the root `Cargo.toml` to release it.

## When vrfkit catches up

The `vrfkit-bump` workflow counts builds a patch adds as supported. It moves the pin once a
vrfkit tag supports them too, and runs `apply --prune`, which drops every patch vrfkit already
contains. If a patch no longer applies, the PR is a draft and says so: `edit`, fix or drop the
commit, `save`, and push to the PR branch.

## Current patches

- `0001`: game build 13.11 payload transform (vrfkit v0.7.0 stops at 13.10). From
  [ValorantReplayParser](https://github.com/michel-giehl/ValorantReplayParser) commit
  `a8242541bdf6` (MIT). Checked on a 13.11 competitive replay: `vrfkit validate` passes with 0
  diagnostics, and the real-replay test passes.
