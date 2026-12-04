//! Names the vrfkit this build parses with, for `PARSER`: the pin in the workspace Cargo.toml
//! (a tag, or the first 12 digits of a commit) and, when patches/vrfkit/series lists patches,
//! `-patched.` and a hash of them (scripts/vrfkit-patch.sh). So a vrfkit bump is one line, the
//! line scripts/vrfkit-bump.sh edits, and every bundle says exactly which parser read it.
use std::path::Path;

fn main() {
    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let manifest = root.join("Cargo.toml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest).expect("read the workspace Cargo.toml");
    let line = text
        .lines()
        .find(|l| l.starts_with("vrfkit ") || l.starts_with("vrfkit="))
        .expect("the workspace Cargo.toml has a vrfkit dependency");
    let value = |key: &str| {
        line.split(&format!("{key} = \"")).nth(1).and_then(|rest| rest.split('"').next())
    };
    let mut pin = value("tag")
        .map(str::to_owned)
        .or_else(|| value("rev").map(|rev| rev.chars().take(12).collect()))
        .expect("vrfkit is pinned with `tag = \"…\"` or `rev = \"…\"`");

    let patches = root.join("patches/vrfkit");
    let series = patches.join("series");
    println!("cargo:rerun-if-changed={}", series.display());
    let names: Vec<String> = std::fs::read_to_string(&series)
        .unwrap_or_default()
        .lines()
        .map(|l| l.split('#').next().unwrap().trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect();
    if !names.is_empty() {
        // FNV-1a over the patch files in order: no build dependency needed.
        let mut hash: u32 = 0x811c_9dc5;
        for name in &names {
            let path = patches.join(name);
            println!("cargo:rerun-if-changed={}", path.display());
            let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            for b in name.bytes().chain(bytes) {
                hash = (hash ^ u32::from(b)).wrapping_mul(0x0100_0193);
            }
        }
        pin = format!("{pin}-patched.{hash:08x}");
    }
    println!("cargo:rustc-env=VRF_SHARE_VRFKIT_PIN={pin}");
}
