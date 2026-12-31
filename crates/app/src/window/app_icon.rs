//! The pictures the OS shows for dotori. The tray shows the acorn as it is, but for macOS's menu
//! bar, which shows it as a template, in one color of the bar's choosing like its own items.
//! Everywhere else the app shows its icon, the acorn on the logo's tile like every other app's
//! icon: on macOS, in the Dock while a window is open, and on Linux, from the desktop file, a
//! raised tile on macOS's 1024-point icon grid; on Windows, on the program file, its shortcuts and
//! each window's taskbar button, a flat tile that fills the icon. The build script draws the
//! program file's from the same art. The page a browser opens carries files drawn from it too.

use image::RgbaImage;

mod art;

use crate::window::parts::css;
use crate::window::themes::LOGO;

/// The tray's picture as rows of RGBA, `side` pixels square.
pub(crate) fn rgba(side: u32) -> Vec<u8> {
    tray(side).into_raw()
}

const MENU_BAR_SHARE: f32 = 16. / 22.;

fn tray(side: u32) -> RgbaImage {
    image(in_logo_colors(|colors| art::acorn(side, 1., colors)), side)
}

/// The acorn in black alone, centered at 16 points inside macOS's 22-point menu bar canvas,
/// `side` pixels square, as rows of RGBA. macOS draws a template from its shape alone, white on a
/// dark or tinted menu bar and black on a light one.
pub(crate) fn template_rgba(side: u32) -> Vec<u8> {
    template(side).into_raw()
}

fn template(side: u32) -> RgbaImage {
    let black = "#000000";
    let colors = art::Colors {
        cap: black,
        nut: black,
        tile: black,
    };
    image(art::acorn(side, MENU_BAR_SHARE, colors), side)
}

fn icon(side: u32) -> RgbaImage {
    let plate = if cfg!(target_os = "windows") {
        art::FLAT
    } else {
        art::RAISED
    };
    on(plate, side)
}

fn on(plate: art::Plate, side: u32) -> RgbaImage {
    image(
        in_logo_colors(|colors| art::tiled(side, plate, colors)),
        side,
    )
}

fn in_logo_colors<T>(draw: impl FnOnce(art::Colors) -> T) -> T {
    let [cap, nut, tile] = [LOGO.0.cap, LOGO.0.nut, LOGO.0.tile].map(css);
    draw(art::Colors {
        cap: &cap,
        nut: &nut,
        tile: &tile,
    })
}

fn image(pixmap: resvg::tiny_skia::Pixmap, side: u32) -> RgbaImage {
    let mut image = RgbaImage::new(side, side);
    for (pixel, drawn) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = drawn.demultiply();
        pixel.0 = [color.red(), color.green(), color.blue(), color.alpha()];
    }
    image
}

/// Shows the app's icon on the window's taskbar button and in its corner, on Windows. Elsewhere a
/// window has no icon of its own: macOS shows the app's in the Dock, Linux takes the desktop
/// file's, and asking GPUI for an X11 window's handle panics.
pub(crate) fn show_on(window: &gpui::Window) {
    if !cfg!(target_os = "windows") {
        return;
    }
    use raw_window_handle::HasWindowHandle;
    use raw_window_handle::RawWindowHandle;
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let (Some(small), Some(big)) = (encoded(icon(32)), encoded(icon(64))) else {
        return;
    };
    if let Err(error) = dotori_native::set_window_icon(handle.hwnd.get(), (&small, 32), (&big, 64))
    {
        eprintln!("dotori: the window keeps its old icon: {error}");
    }
}

/// Shows the app's icon in the Dock, on macOS, where a program without an app
/// bundle would get a generic one. Elsewhere it does nothing.
pub(crate) fn show_in_dock() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let Some(png) = encoded(icon(DOCK_SIDE)) else {
        return;
    };
    if let Err(error) = dotori_native::set_dock_icon(&png) {
        eprintln!("dotori: the Dock keeps its old icon: {error}");
    }
}

const DOCK_SIDE: u32 = 512;

/// Writes the app's icon as this OS shows it, `side` pixels square, as a PNG file at `path`, for
/// the macOS app bundle and the Linux package.
pub(crate) fn write_png(side: u32, path: &std::path::Path) -> Result<(), String> {
    std::fs::write(path, icon_png(side)?).map_err(|error| format!("{}: {error}", path.display()))
}

/// The app's icon as [`write_png`] writes it, as the bytes of a PNG file.
pub(crate) fn icon_png(side: u32) -> Result<Vec<u8>, String> {
    encoded(icon(side)).ok_or_else(|| String::from("the icon does not encode"))
}

/// Writes the icon a phone's home screen shows for dotori's page in a browser, as [`write_png`]
/// writes the app's. The page carries the ones in `crates/app/icons`.
pub(crate) fn write_page_png(side: u32, path: &std::path::Path) -> Result<(), String> {
    let png = encoded(on(art::UNCUT, side)).ok_or("the icon does not encode")?;
    std::fs::write(path, png).map_err(|error| format!("{}: {error}", path.display()))
}

fn encoded(image: RgbaImage) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

#[cfg(test)]
#[path = "app_icon.test.rs"]
mod tests;
