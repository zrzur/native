//! Windows: the exe's icon and version information.
//!
//! Icon resource 1 is the app icon (Explorer, the taskbar, the Start menu
//! shortcut); GPUI also loads resource 1 as every window's icon. The
//! product version is `ZRZUR_VERSION` at build time (the release's
//! `YY.M.N`), else the crate version; the code reads it as
//! `env!("ZRZUR_VERSION")`.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=ZRZUR_VERSION");
    println!("cargo:rerun-if-env-changed=ZRZUR_UPDATE_FEED");
    let version = std::env::var("ZRZUR_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap());
    println!("cargo:rustc-env=ZRZUR_VERSION={version}");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("../../packaging/windows/zrzur.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    // FILEVERSION wants four numbers: 26.5.0-beta.2 -> 26,5,0,0
    let mut nums: Vec<u16> = version
        .split(['.', '-', '+'])
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect();
    nums.resize(4, 0);
    let numeric = nums
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let icon_path = icon.to_string_lossy().replace('\\', "/");
    let rc = format!(
        r#"#include <winver.h>
1 ICON "{icon_path}"
VS_VERSION_INFO VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Zrzur"
      VALUE "FileDescription", "Zrzur"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "zrzur"
      VALUE "LegalCopyright", "Zrzur contributors, AGPL-3.0-only. Based on Stoat (formerly Revolt)."
      VALUE "OriginalFilename", "zrzur.exe"
      VALUE "ProductName", "Zrzur"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("zrzur.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
