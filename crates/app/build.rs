//! Builds the icon of the Windows program, the acorn on its flat tile as the windows draw it, so
//! the file, its shortcuts and the taskbar show it. Linux takes its icon from the desktop file, and
//! on macOS the windows put it in the Dock as they start. The colors are the logo's light ones, as
//! `LOGO` in the windows' themes has them.

use std::env;
use std::fs;
use std::path::PathBuf;

#[allow(dead_code, reason = "the build script draws only the Windows icon")]
#[path = "src/window/app_icon/art.rs"]
mod art;

const COLORS: art::Colors = art::Colors {
    cap: "#5B3A1E",
    nut: "#C98A4B",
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
    fs::write(&script, format!("1 ICON \"{path}\"\n")).expect("the resource script is written");
    embed_resource::compile(&script, embed_resource::NONE)
        .manifest_optional()
        .expect("the icon is built into the program");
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
