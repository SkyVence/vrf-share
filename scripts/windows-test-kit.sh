#!/usr/bin/env bash
# Build Windows test binaries on Linux (cargo-xwin) for testing install/uninstall/update in a VM.
#   scripts/windows-test-kit.sh <out-dir>
# <out-dir>/current/            vrf-share.exe + vrf-share-tray.exe at the workspace version
# <out-dir>/release/            a fake "next patch" release: zip + SHA256SUMS.txt + latest.json
#                               (GitHub releases API shape; serve it and set VRF_SHARE_UPDATE_URL)
# Needs: cargo install cargo-xwin; rustup target add x86_64-pc-windows-msvc; rustup component
# add llvm-tools (lld-link/llvm-lib are symlinked from it). Test builds only (test-updates).
set -euo pipefail
out=$(realpath -m "${1:?out dir}")
base_url=${BASE_URL:-http://10.0.2.2:8765}
root=$(cd "$(dirname "$0")/.." && pwd)
t=x86_64-pc-windows-msvc
tools=$(mktemp -d)
bin=$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin
ln -s "$bin/rust-lld" "$tools/lld-link"; ln -s "$bin/llvm-ar" "$tools/llvm-lib"; ln -s "$bin/llvm-ar" "$tools/llvm-ar"
export PATH="$tools:$PATH"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static"
build() { (cd "$root" && cargo xwin build --release --features test-updates -p vrf-share-cli -p vrf-share-tray --target $t); }
pack() { cp "$root/target/$t/release/vrf-share.exe" "$root/target/$t/release/vrf-share-tray.exe" "$root"/{LICENSE,NOTICE.md,README.md} "$1/"; }

rm -rf "$out"; mkdir -p "$out/current" "$out/release" "$out/next"
cur=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
next=$(echo "$cur" | awk -F. '{print $1"."$2"."$3+1}')
build; pack "$out/current"

cp "$root/Cargo.toml" "$root/Cargo.lock" "$tools/"
trap 'cp "$tools/Cargo.toml" "$tools/Cargo.lock" "$root/"' EXIT
sed -i "0,/^version = \"$cur\"/s//version = \"$next\"/" "$root/Cargo.toml"
build; pack "$out/next"
zip="vrf-share-v$next-$t.zip"
(cd "$out/next" && zip -qr "$out/release/$zip" .)
(cd "$out/release" && sha256sum "$zip" > SHA256SUMS.txt)
cat > "$out/release/latest.json" <<JSON
{"tag_name":"v$next","html_url":"$base_url/","draft":false,"prerelease":false,
 "assets":[{"name":"$zip","browser_download_url":"$base_url/$zip"},
           {"name":"SHA256SUMS.txt","browser_download_url":"$base_url/SHA256SUMS.txt"}]}
JSON
echo "current $cur -> $out/current; fake release v$next -> $out/release (serve it at $base_url)"
