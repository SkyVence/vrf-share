//! Reads the vrfkit pin (tag or commit) from the workspace Cargo.toml into `PARSER`, so a vrfkit
//! bump is a one-line change: the line scripts/vrfkit-bump.sh edits.
fn main() {
    let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../Cargo.toml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest).expect("read the workspace Cargo.toml");
    let line = text
        .lines()
        .find(|l| l.starts_with("vrfkit ") || l.starts_with("vrfkit="))
        .expect("the workspace Cargo.toml has a vrfkit dependency");
    let value = |key: &str| {
        line.split(&format!("{key} = \""))
            .nth(1)
            .and_then(|rest| rest.split('"').next())
    };
    // A release tag ("v0.7.0"), or the first 12 digits of a commit on vrfkit's main branch.
    let pin = value("tag")
        .map(str::to_owned)
        .or_else(|| value("rev").map(|rev| rev.chars().take(12).collect()))
        .expect("vrfkit is pinned with `tag = \"…\"` or `rev = \"…\"`");
    println!("cargo:rustc-env=VRF_SHARE_VRFKIT_PIN={pin}");
}
