use std::io::Cursor;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use dotori_native::desktop::Pixels;
use image::DynamicImage;
use image::ImageEncoder;
use image::RgbImage;
use image::RgbaImage;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use serde::Deserialize;
use serde::Deserializer;
use serde::Serialize;
use serde::Serializer;

use crate::model::Frame;
use crate::protocol::Failure;

/// The longest side of a picture, in pixels.
pub const LONG_EDGE: u32 = 1456;

/// The most tokens a picture may cost a model that reads one token for each square of
/// [`PATCH`] pixels on a side.
pub const MOST_TOKENS: u32 = 1600;

/// The side of the square of pixels a model reads as one token.
pub const PATCH: u32 = 28;

/// The most bytes an encoded picture may take, so an answer with one fits the helper's message
/// cap.
pub const MOST_BYTES: usize = 2 * 1024 * 1024;

const QUALITIES: [u8; 3] = [85, 70, 50];

/// How a picture is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    Png,
    Jpeg,
}

/// A picture of a window, scaled down to cost a bounded number of tokens and encoded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shot {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    #[serde(serialize_with = "to_base64", deserialize_with = "from_base64")]
    pub bytes: Vec<u8>,
    /// Where the window sat on screen as the picture was taken.
    pub frame: Frame,
}

/// The tokens a picture of `width` by `height` pixels costs.
#[must_use]
pub fn tokens(width: u32, height: u32) -> u32 {
    width.div_ceil(PATCH).saturating_mul(height.div_ceil(PATCH))
}

/// The size a `width` by `height` picture is scaled down to, keeping its shape, so its longest
/// side is at most [`LONG_EDGE`] and it costs at most [`MOST_TOKENS`]. A picture within both
/// keeps its size.
#[must_use]
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    let (width, height) = (width.max(1), height.max(1));
    let long = f64::from(width.max(height));
    let area = f64::from(width) * f64::from(height);
    let budget = f64::from(MOST_TOKENS) * f64::from(PATCH * PATCH);
    let mut scale = (f64::from(LONG_EDGE) / long)
        .min((budget / area).sqrt())
        .min(1.0);
    loop {
        let fitted = (
            scaled(width, scale).min(LONG_EDGE),
            scaled(height, scale).min(LONG_EDGE),
        );
        if tokens(fitted.0, fitted.1) <= MOST_TOKENS {
            return fitted;
        }
        scale *= 0.99;
    }
}

fn scaled(side: u32, scale: f64) -> u32 {
    ((f64::from(side) * scale).floor() as u32).max(1)
}

pub(crate) fn shot(pixels: Pixels) -> Result<Shot, Failure> {
    let Pixels {
        width,
        height,
        rgba,
        frame,
    } = pixels;
    let frame = Frame::from(frame);
    let image = RgbaImage::from_raw(width, height, rgba).ok_or_else(|| {
        Failure::Other(String::from(
            "the window's picture does not hold as many pixels as its size",
        ))
    })?;
    let (across, down) = fit(width, height);
    let image = if (across, down) == (width, height) {
        image
    } else {
        image::imageops::resize(&image, across, down, FilterType::CatmullRom)
    };
    let image = DynamicImage::ImageRgba8(image).into_rgb8();
    let png = png(&image)?;
    let mut smallest = Shot {
        format: Format::Png,
        width: across,
        height: down,
        bytes: png,
        frame,
    };
    for quality in QUALITIES {
        let jpeg = jpeg(&image, quality)?;
        if jpeg.len() < smallest.bytes.len() {
            smallest.format = Format::Jpeg;
            smallest.bytes = jpeg;
        }
        if smallest.bytes.len() <= MOST_BYTES {
            return Ok(smallest);
        }
    }
    Err(Failure::Other(String::from(
        "the window's picture stays too large to send even when compressed",
    )))
}

fn png(image: &RgbImage) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(encoding)?;
    Ok(bytes)
}

fn jpeg(image: &RgbImage, quality: u8) -> Result<Vec<u8>, Failure> {
    let mut bytes = Cursor::new(Vec::new());
    JpegEncoder::new_with_quality(&mut bytes, quality)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(encoding)?;
    Ok(bytes.into_inner())
}

fn encoding(error: image::ImageError) -> Failure {
    Failure::Other(format!(
        "the window's picture could not be encoded: {error}"
    ))
}

fn to_base64<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&BASE64_STANDARD.encode(bytes))
}

fn from_base64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(deserializer)?;
    BASE64_STANDARD
        .decode(text)
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
#[path = "picture.test.rs"]
mod tests;
