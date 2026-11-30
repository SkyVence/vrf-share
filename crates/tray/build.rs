//! Embeds the Windows manifest, icon and version info (see crates/winres).
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let windows_msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !windows_msvc {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("resources.res");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    vrf_share_winres::write(
        &out,
        &vrf_share_winres::Resources {
            version: &version,
            file_description: "vrf-share (tray app and installer)",
            original_filename: "vrf-share-tray.exe",
            icon_sizes: &[16, 20, 24, 32, 40, 48, 64, 256],
        },
    )
    .expect("write resources.res");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
