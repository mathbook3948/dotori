//! The part of a window's picture that the owner's card shows for a click aimed at a point in it,
//! with the point marked, so the owner sees where the click lands before allowing it.

use std::io::Cursor;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use dotori_desktop::AROUND;
use dotori_desktop::Shot;
use image::Rgb;
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;

/// The most pixels across and down of the part shown.
pub(crate) const SHOWN: (u32, u32) = AROUND;

const RING: (f64, f64) = (14.0, 19.0);
const RING_LIGHT: (f64, f64) = (15.5, 17.5);
const DARK: Rgb<u8> = Rgb([20, 20, 20]);
const LIGHT: Rgb<u8> = Rgb([255, 255, 255]);
const QUALITY: u8 = 85;

/// The part of `picture` around the point `x`, `y`, with a ring around the point, as a JPEG in
/// base64. None when the picture cannot be read.
pub(crate) fn marked(picture: &Shot, x: u32, y: u32) -> Option<String> {
    let around = dotori_desktop::around(picture, x, y)?;
    let mut part = image::load_from_memory_with_format(&around.png, image::ImageFormat::Png)
        .ok()?
        .into_rgb8();
    ring(
        &mut part,
        (f64::from(x - around.left), f64::from(y - around.top)),
    );
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(Cursor::new(&mut bytes), QUALITY)
        .encode_image(&part)
        .ok()?;
    Some(BASE64_STANDARD.encode(bytes))
}

/// The marked part `marked` made, back as its pixels.
pub(crate) fn unmarked(encoded: &str) -> Option<image::RgbaImage> {
    let bytes = BASE64_STANDARD.decode(encoded).ok()?;
    let part = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).ok()?;
    let (width, height) = (part.width(), part.height());
    (width <= SHOWN.0 && height <= SHOWN.1).then(|| part.into_rgba8())
}

fn ring(part: &mut RgbImage, (x, y): (f64, f64)) {
    for (across, down, pixel) in part.enumerate_pixels_mut() {
        let distance = (f64::from(across) + 0.5 - x).hypot(f64::from(down) + 0.5 - y);
        if (RING_LIGHT.0..=RING_LIGHT.1).contains(&distance) {
            *pixel = LIGHT;
        } else if (RING.0..=RING.1).contains(&distance) {
            *pixel = DARK;
        }
    }
}

#[cfg(test)]
#[path = "desktop_spot.test.rs"]
mod tests;
