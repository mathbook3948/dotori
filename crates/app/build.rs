//! Builds the icon and the version of the Windows program. The icon is the acorn on its flat tile
//! as the windows draw it, so the file, its shortcuts and the taskbar show it. Linux takes its icon
//! from the desktop file, and on macOS the windows put it in the Dock as they start. The colors are
//! the logo's light ones, as `LOGO` in the windows' themes has them.

use std::env;
use std::fs;
use std::path::PathBuf;

#[allow(dead_code, reason = "the build script draws only the Windows icon")]
#[path = "src/window/app_icon/art.rs"]
mod art;

const COLORS: art::Colors = art::Colors {
    cap: "#5B3A1E",
    nut: "#B67839",
    tile: "#F7F3EE",
};
/// Every size Windows 11 shows an app's icon at in the title bar, on the taskbar and in the Start
/// menu, from 100% to 400% display scale, so it scales none there, and 128 for Explorer's large
/// icons.
const SIDES: [u32; 15] = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256];

fn main() {
    println!("cargo:rerun-if-changed=src/window/acorn.svg");
    println!("cargo:rerun-if-changed=src/window/app_icon/art.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo names the output folder"));
    let icon = out.join("dotori.ico");
    fs::write(&icon, ico(&SIDES.map(png))).expect("the icon is written");
    let script = out.join("dotori.rc");
    let path = icon.display().to_string().replace('\\', "\\\\");
    fs::write(&script, format!("1 ICON \"{path}\"\n{}", version_info()))
        .expect("the resource script is written");
    embed_resource::compile(&script, embed_resource::NONE)
        .manifest_optional()
        .expect("the icon is built into the program");
}

/// The version Windows shows for the program and names in its record of a crash or a hang.
fn version_info() -> String {
    let version = env::var("CARGO_PKG_VERSION").expect("cargo names the version");
    let part = |name: &str| env::var(name).expect("cargo names the parts of the version");
    let numbers = format!(
        "{},{},{},0",
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH"),
    );
    format!(
        r#"1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Dotori"
      VALUE "FileVersion", "{version}"
      VALUE "OriginalFilename", "dotori.exe"
      VALUE "ProductName", "Dotori"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}

fn png(side: u32) -> (u32, Vec<u8>) {
    let icon = art::tiled(side, art::FLAT, COLORS);
    (side, icon.encode_png().expect("the icon encodes"))
}

/// An ICO file of PNG images, which Windows reads at every size since Vista.
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = images.len() as u16;
    let mut file = Vec::new();
    file.extend_from_slice(&0u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (side, data) in images {
        let edge = if *side >= 256 { 0 } else { *side as u8 };
        file.extend_from_slice(&[edge, edge, 0, 0]);
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&32u16.to_le_bytes());
        file.extend_from_slice(&(data.len() as u32).to_le_bytes());
        file.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in images {
        file.extend_from_slice(data);
    }
    file
}
