#!/usr/bin/env bash
# Point the workspace at the vrfkit revision that supports the newest game build, and bump the
# patch version so merging the change releases it (see .github/workflows/vrfkit-bump.yml).
#
#   scripts/vrfkit-bump.sh            # decide and edit Cargo.toml + Cargo.lock
#   scripts/vrfkit-bump.sh --check    # only print what it would do
#
# Choice: the newest vrfkit tag, unless vrfkit's main branch already supports a newer game build
# than that tag; then the exact main commit (a `rev` pin), so players aren't left waiting days
# for the tag. A later run moves the pin back to a tag once one covers the same builds.
# Commits on main that add no game build are ignored. Builds our own patches add
# (patches/vrfkit) count as supported, so a patched build only moves to a vrfkit tag that has it.
# After moving the pin it re-applies the patches and drops those vrfkit now contains.
#
# Writes changed, pin, builds, from_builds, version, branch and patches to $GITHUB_OUTPUT when
# set. patches is "ok", or "conflict" when a patch no longer applies (the PR then needs a fix).
set -euo pipefail

REPO_URL=https://github.com/yakisoba0728/vrfkit
TRANSFORMS=crates/vrf-transform/src/lib.rs
check=false
[ "${1:-}" = "--check" ] && check=true

cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"

out() { echo "$1=$2"; [ -n "${GITHUB_OUTPUT:-}" ] && echo "$1=$2" >> "$GITHUB_OUTPUT"; return 0; }

line=$(grep -E '^vrfkit *=' Cargo.toml)
cur_tag=$(sed -nE 's/.*tag *= *"([^"]+)".*/\1/p' <<< "$line")
cur_rev=$(sed -nE 's/.*rev *= *"([^"]+)".*/\1/p' <<< "$line")
cur_ref=${cur_tag:-$cur_rev}
[ -n "$cur_ref" ] || { echo "can't find vrfkit's tag or rev in Cargo.toml" >&2; exit 1; }

src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
git clone -q --filter=blob:none --no-checkout "$REPO_URL" "$src"
git -C "$src" fetch -q --tags origin

newer() { [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -1)" = "$1" ]; }

# Newest game build ("13.10") whose payload transform a vrfkit revision registers.
newest_build() {
  git -C "$src" show "$1:$TRANSFORMS" \
    | grep -oE '^[[:space:]]+V[0-9]+ +V[0-9]+_[0-9]+ +"[0-9]+\.[0-9]+"' \
    | grep -oE '[0-9]+\.[0-9]+' | sort -V | tail -1
}

latest_tag=$(git -C "$src" tag -l 'v*' | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -1)
main_sha=$(git -C "$src" rev-parse origin/main)
cur_max=$(newest_build "$cur_ref")
# Builds our patches add (the vendored, patched vrf-transform).
vendored=vendor/vrfkit/vrf-transform/src/lib.rs
if [ -f "$vendored" ]; then
  patched_max=$(grep -oE '^[[:space:]]+V[0-9]+ +V[0-9]+_[0-9]+ +"[0-9]+\.[0-9]+"' "$vendored" \
    | grep -oE '[0-9]+\.[0-9]+' | sort -V | tail -1)
  if newer "$patched_max" "$cur_max"; then
    echo "patched: builds up to $patched_max"
    cur_max=$patched_max
  fi
fi
tag_max=$(newest_build "$latest_tag")
main_max=$(newest_build "$main_sha")
echo "pinned $cur_ref: builds up to $cur_max"
echo "latest tag $latest_tag: up to $tag_max; main ${main_sha:0:12}: up to $main_max"

new_tag= new_rev=
if ! newer "$main_max" "$tag_max"; then
  # The newest tag covers everything main does.
  if [ "$latest_tag" != "$cur_tag" ] && ! newer "$cur_max" "$tag_max"; then new_tag=$latest_tag; fi
elif newer "$main_max" "$cur_max"; then
  new_rev=$main_sha
fi

if [ -z "$new_tag$new_rev" ]; then
  out changed false
  exit 0
fi

pin=${new_tag:-${new_rev:0:12}}
builds=$(newest_build "${new_tag:-$new_rev}")
version=$(sed -nE '/^\[workspace\.package\]/,/^\[/ s/^version *= *"([^"]+)".*/\1/p' Cargo.toml)
IFS=. read -r major minor patch <<< "$version"
next="$major.$minor.$((patch + 1))"
out changed true
out pin "$pin"
out builds "$builds"
out from_builds "$cur_max"
out version "$next"
# One PR per tag, and one per new game build on main (not per main commit).
if [ -n "$new_tag" ]; then out branch "bot/vrfkit-$new_tag"; else out branch "bot/vrfkit-main-$builds"; fi
$check && exit 0

if [ -n "$new_tag" ]; then ref="tag = \"$new_tag\""; else ref="rev = \"$new_rev\""; fi
sed -i -E "s|^vrfkit *=.*|vrfkit = { git = \"$REPO_URL\", $ref, default-features = false }|" Cargo.toml
sed -i -E "/^\[workspace\.package\]/,/^\[/ s|^version *= *\"[^\"]+\"|version = \"$next\"|" Cargo.toml
cargo update -q -p vrfkit
cargo update -q -w
if scripts/vrfkit-patch.sh apply --prune; then out patches ok; else out patches conflict; fi
