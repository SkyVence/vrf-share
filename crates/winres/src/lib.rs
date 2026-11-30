//! Windows resources without `rc.exe`: writes a compiled `.res` file (application manifest,
//! icon, version info) that `link.exe` / `lld-link` take as a plain input. Used from build
//! scripts, so it also works when cross-building with cargo-xwin.
//!
//! The manifest turns on Common Controls v6 (modern dialogs, needed by TaskDialog),
//! per-monitor DPI awareness (sharp text), UTF-8 and long paths.

pub mod icon;

use std::path::Path;

pub struct Resources<'a> {
    /// `major.minor.patch` (from CARGO_PKG_VERSION).
    pub version: &'a str,
    pub file_description: &'a str,
    pub original_filename: &'a str,
    /// Square icon sizes to embed (e.g. 16, 24, 32, 48, 64, 256), drawn by [`icon::rgba`].
    pub icon_sizes: &'a [u32],
}

const LANG_EN_US: u16 = 0x0409;
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;

pub const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#;

/// Write the `.res` file. Call from build.rs and pass the path to the linker
/// (`cargo:rustc-link-arg-bins=<path>`), for `target_env = "msvc"` only.
pub fn write(out: &Path, r: &Resources) -> std::io::Result<()> {
    std::fs::write(out, build(r))
}

pub fn build(r: &Resources) -> Vec<u8> {
    // A .res file starts with an empty entry.
    let mut res = Vec::new();
    res.extend(0u32.to_le_bytes());
    res.extend(32u32.to_le_bytes());
    res.extend([0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    res.extend([0u8; 16]);

    entry(&mut res, RT_MANIFEST, 1, MANIFEST.as_bytes());

    let mut group = Vec::new();
    group.extend(0u16.to_le_bytes());
    group.extend(1u16.to_le_bytes());
    group.extend((r.icon_sizes.len() as u16).to_le_bytes());
    for (i, &s) in r.icon_sizes.iter().enumerate() {
        let id = i as u16 + 1;
        let dib = dib(s, &icon::rgba(s));
        let side = if s >= 256 { 0 } else { s as u8 };
        group.extend([side, side, 0, 0]);
        group.extend(1u16.to_le_bytes());
        group.extend(32u16.to_le_bytes());
        group.extend((dib.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        entry(&mut res, RT_ICON, id, &dib);
    }
    if !r.icon_sizes.is_empty() {
        entry(&mut res, RT_GROUP_ICON, 1, &group);
    }

    entry(&mut res, RT_VERSION, 1, &version_info(r));
    res
}

fn pad4(b: &mut Vec<u8>) {
    while !b.len().is_multiple_of(4) {
        b.push(0);
    }
}

fn entry(res: &mut Vec<u8>, typ: u16, name: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes()); // header size
    res.extend([0xFF, 0xFF]);
    res.extend(typ.to_le_bytes());
    res.extend([0xFF, 0xFF]);
    res.extend(name.to_le_bytes());
    res.extend(0u32.to_le_bytes()); // data version
    res.extend(0x1030u16.to_le_bytes()); // MOVEABLE | PURE | DISCARDABLE
    res.extend(LANG_EN_US.to_le_bytes());
    res.extend(0u32.to_le_bytes()); // version
    res.extend(0u32.to_le_bytes()); // characteristics
    res.extend(data);
    pad4(res);
}

/// 32-bit BGRA DIB as stored in an icon resource: header with double height, bottom-up pixels,
/// then an all-zero AND mask (the alpha channel does the masking).
fn dib(s: u32, rgba: &[u8]) -> Vec<u8> {
    let mask_row = s.div_ceil(32) * 4;
    let mut b = Vec::new();
    b.extend(40u32.to_le_bytes());
    b.extend((s as i32).to_le_bytes());
    b.extend((2 * s as i32).to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(32u16.to_le_bytes());
    b.extend(0u32.to_le_bytes()); // BI_RGB
    b.extend((s * s * 4 + mask_row * s).to_le_bytes());
    b.extend([0u8; 16]);
    for y in (0..s).rev() {
        for x in 0..s {
            let i = ((y * s + x) * 4) as usize;
            b.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    b.extend(std::iter::repeat_n(0u8, (mask_row * s) as usize));
    b
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect()
}

/// One VERSIONINFO block: wLength, wValueLength, wType, key, padding, value, padding, children.
fn node(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0, 0];
    b.extend(value_len.to_le_bytes());
    b.extend((text as u16).to_le_bytes());
    b.extend(utf16z(key));
    pad4(&mut b);
    b.extend(value);
    for c in children {
        pad4(&mut b);
        b.extend(c);
    }
    let len = b.len() as u16;
    b[..2].copy_from_slice(&len.to_le_bytes());
    b
}

fn string(key: &str, value: &str) -> Vec<u8> {
    let v = utf16z(value);
    node(key, &v, (v.len() / 2) as u16, true, &[])
}

fn version_info(r: &Resources) -> Vec<u8> {
    let mut parts = r.version.split(['.', '-', '+']).map(|p| p.parse::<u16>().unwrap_or(0));
    let (a, b, c) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let ms = (a as u32) << 16 | b as u32;
    let ls = (c as u32) << 16;
    let mut fixed = Vec::new();
    for v in [0xFEEF04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend(v.to_le_bytes());
    }
    let table = node(
        "040904B0",
        &[],
        0,
        true,
        &[
            string("CompanyName", "vrf-share contributors"),
            string("FileDescription", r.file_description),
            string("FileVersion", r.version),
            string("InternalName", r.original_filename.trim_end_matches(".exe")),
            string("LegalCopyright", "Apache-2.0"),
            string("OriginalFilename", r.original_filename),
            string("ProductName", "vrf-share"),
            string("ProductVersion", r.version),
        ],
    );
    let sfi = node("StringFileInfo", &[], 0, true, &[table]);
    let var = node("Translation", &[0x09, 0x04, 0xB0, 0x04], 4, false, &[]);
    let vfi = node("VarFileInfo", &[], 0, true, &[var]);
    node("VS_VERSION_INFO", &fixed, fixed.len() as u16, false, &[sfi, vfi])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn res_is_well_formed() {
        let r = Resources { version: "1.2.3", file_description: "x", original_filename: "x.exe", icon_sizes: &[16, 256] };
        let res = build(&r);
        // Walk the entries: each header + data, DWORD aligned, must end exactly at the end.
        let (mut off, mut types) = (0usize, Vec::new());
        while off < res.len() {
            let size = u32::from_le_bytes(res[off..off + 4].try_into().unwrap()) as usize;
            let header = u32::from_le_bytes(res[off + 4..off + 8].try_into().unwrap()) as usize;
            types.push(u16::from_le_bytes(res[off + 10..off + 12].try_into().unwrap()));
            off += (header + size).div_ceil(4) * 4;
        }
        assert_eq!(off, res.len());
        assert_eq!(types, vec![0, RT_MANIFEST, RT_ICON, RT_ICON, RT_GROUP_ICON, RT_VERSION]);
    }
}
