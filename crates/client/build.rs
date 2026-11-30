// Expose the target triple so the updater can pick the matching release asset.
fn main() {
    println!("cargo:rustc-env=VRF_SHARE_TARGET={}", std::env::var("TARGET").unwrap());
    println!("cargo:rerun-if-env-changed=VRF_SHARE_ENDPOINT");
    println!("cargo:rerun-if-env-changed=VRF_SHARE_CLIENT_KEY");
}
