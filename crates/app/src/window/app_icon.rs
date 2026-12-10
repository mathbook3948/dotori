//! The picture the OS shows for dotori: the assistant's picture the owner chose, or else the
//! acorn. The tray shows it cut to the rounded square the windows draw it in, and on Windows so
//! does each window's taskbar button. On macOS the Dock shows it, while a window is open, as a
//! tile like every other app's icon: on macOS's 1024-point icon grid, 824 points across with a
//! shadow below, the rounded square a superellipse close to macOS's continuous corners, filled
//! with the owner's picture or with the acorn on the logo's tile color.

use std::path::Path;

use image::RgbaImage;
use image::imageops::FilterType;

use crate::window::identity;
use crate::window::parts::acorn_svg;
use crate::window::parts::css;
use crate::window::themes::LOGO;
use crate::window::tokens::AVATAR;

/// The picture as rows of RGBA, `side` pixels square.
pub(crate) fn rgba(side: u32) -> Vec<u8> {
    identity::icon()
        .and_then(|path| picture(&path, side))
        .unwrap_or_else(|| acorn(side))
        .into_raw()
}

fn picture(path: &Path, side: u32) -> Option<RgbaImage> {
    let mut tile = square(path, side)?;
    let half = side as f32 / 2.;
    let radius = side as f32 * CORNER;
    let straight = half - radius;
    for (x, y, pixel) in tile.enumerate_pixels_mut() {
        let dx = ((x as f32 + 0.5 - half).abs() - straight).max(0.);
        let dy = ((y as f32 + 0.5 - half).abs() - straight).max(0.);
        let cover = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0., 1.);
        pixel.0[3] = (f32::from(pixel.0[3]) * cover) as u8;
    }
    Some(tile)
}

fn square(path: &Path, side: u32) -> Option<RgbaImage> {
    let image = image::open(path).ok()?.to_rgba8();
    let edge = image.width().min(image.height());
    let square = image::imageops::crop_imm(
        &image,
        (image.width() - edge) / 2,
        (image.height() - edge) / 2,
        edge,
        edge,
    )
    .to_image();
    Some(image::imageops::resize(
        &square,
        side,
        side,
        FilterType::Lanczos3,
    ))
}

const CORNER: f32 = 17. / AVATAR;

fn acorn(side: u32) -> RgbaImage {
    drawn(&acorn_svg(side as f32), side)
}

fn dock(picture: Option<&Path>, side: u32) -> RgbaImage {
    let scale = side as f32 / GRID;
    let mut icon = drawn(&tile_svg(side, &css(LOGO.0.tile), true), side);
    let picture = picture.and_then(|path| square(path, (BODY * scale).round() as u32));
    let Some(picture) = picture else {
        let acorn = drawn(&acorn_svg(BODY * scale * ACORN_SHARE), side);
        image::imageops::overlay(&mut icon, &acorn, 0, 0);
        return icon;
    };
    let shape = drawn(&tile_svg(side, "#FFFFFF", false), side);
    let inset = ((GRID - BODY) / 2. * scale).round() as u32;
    let mut cut = RgbaImage::new(side, side);
    image::imageops::replace(&mut cut, &picture, i64::from(inset), i64::from(inset));
    for (pixel, shape) in cut.pixels_mut().zip(shape.pixels()) {
        pixel.0[3] = (u16::from(pixel.0[3]) * u16::from(shape.0[3]) / 255) as u8;
    }
    image::imageops::overlay(&mut icon, &cut, 0, 0);
    icon
}

const GRID: f32 = 1024.;
const BODY: f32 = 824.;
const ACORN_SHARE: f32 = 0.84;
const SHAPE_EXPONENT: f32 = 5.;
const SHAPE_POINTS: usize = 256;

fn tile_svg(side: u32, fill: &str, shadow: bool) -> String {
    let shadow_filter = if shadow {
        r##"<filter id="s" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="12" flood-color="#000000" flood-opacity="0.28"/></filter>"##
    } else {
        ""
    };
    let filtered = if shadow { r#" filter="url(#s)""# } else { "" };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {GRID} {GRID}" width="{side}" height="{side}"><defs>{shadow_filter}</defs><path d="{}" fill="{fill}"{filtered}/></svg>"#,
        rounded_square()
    )
}

fn rounded_square() -> String {
    let middle = GRID / 2.;
    let half = BODY / 2.;
    let bend = 2. / SHAPE_EXPONENT;
    let mut path = String::new();
    for point in 0..SHAPE_POINTS {
        let turn = std::f32::consts::TAU * point as f32 / SHAPE_POINTS as f32;
        let (sin, cos) = turn.sin_cos();
        let x = middle + half * cos.abs().powf(bend).copysign(cos);
        let y = middle + half * sin.abs().powf(bend).copysign(sin);
        let step = if point == 0 { 'M' } else { 'L' };
        path.push_str(&format!("{step}{x:.2} {y:.2} "));
    }
    path.push('Z');
    path
}

fn drawn(svg: &str, side: u32) -> RgbaImage {
    let empty = || RgbaImage::new(side, side);
    let Ok(tree) = resvg::usvg::Tree::from_str(svg, &Default::default()) else {
        return empty();
    };
    let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(side, side) else {
        return empty();
    };
    let size = tree.size();
    let dx = (side as f32 - size.width()) / 2.;
    let dy = (side as f32 - size.height()) / 2.;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_translate(dx, dy),
        &mut pixmap.as_mut(),
    );
    let mut image = empty();
    for (pixel, drawn) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = drawn.demultiply();
        pixel.0 = [color.red(), color.green(), color.blue(), color.alpha()];
    }
    image
}

/// Shows the picture on the window's taskbar button and in its corner, on Windows. Elsewhere a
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
    let (Some(small), Some(big)) = (png(32), png(64)) else {
        return;
    };
    if let Err(error) = dotori_native::set_window_icon(handle.hwnd.get(), (&small, 32), (&big, 64))
    {
        eprintln!("dotori: the window keeps its old icon: {error}");
    }
}

/// Shows the picture as the app's icon in the Dock, on macOS, where a program without an app
/// bundle would get a generic one. Elsewhere it does nothing.
pub(crate) fn show_in_dock() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let Some(png) = encoded(dock(identity::icon().as_deref(), DOCK_SIDE)) else {
        return;
    };
    if let Err(error) = dotori_native::set_dock_icon(&png) {
        eprintln!("dotori: the Dock keeps its old icon: {error}");
    }
}

const DOCK_SIDE: u32 = 512;

fn png(side: u32) -> Option<Vec<u8>> {
    encoded(RgbaImage::from_raw(side, side, rgba(side))?)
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
