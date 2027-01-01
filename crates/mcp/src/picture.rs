//! The pictures a tool gives beside its text. A tool keeps each one as a file and names it, so
//! whoever shows the picture to a model reads it from there, as small as every model takes it.

use std::fs;
use std::io::Cursor;
use std::io::Read as _;
use std::path::Path;
use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dotori_core::message::ImageFormat;
use image::DynamicImage;
use image::ImageReader;
use image::Limits;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use serde::Deserialize;
use serde::Serialize;

/// The longest side, in pixels, a model is shown a picture at.
pub const LONGEST_SIDE: u32 = 1568;
/// The most bytes of one picture a model is shown.
pub const MOST_BYTES: usize = 3_750_000;
const MOST_ON_DISK: u64 = 50 * 1024 * 1024;
const DECODE_MEMORY: u64 = 512 * 1024 * 1024;
const JPEG_QUALITY: u8 = 85;
const HEAD: u64 = 16;

/// A picture ready for a model: the file it is from, its bytes as base64 and their media type.
#[derive(Debug, PartialEq, Eq)]
pub struct Picture {
    pub path: PathBuf,
    pub media_type: &'static str,
    pub data: String,
}

impl Picture {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.media_type, self.data)
    }
}

/// What a tool call gives: its text, and the files on this PC that keep the pictures the model is
/// to see right after it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    pub text: String,
    pub pictures: Vec<PathBuf>,
}

impl From<String> for Given {
    fn from(text: String) -> Self {
        Self {
            text,
            pictures: Vec::new(),
        }
    }
}

impl From<&str> for Given {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}

/// What the model is told in place of the picture at `path` when it cannot be shown.
pub fn unseen(path: &Path) -> String {
    format!(
        "You have not seen the picture {}, because it could not be read. Do not describe it.",
        path.display()
    )
}

/// The picture at `path`, whichever format it is in, as [`encode`] makes it.
pub fn read(path: &Path) -> Option<Picture> {
    let mut head = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(HEAD)
        .read_to_end(&mut head)
        .ok()?;
    encode(path, ImageFormat::sniff(&head)?)
}

/// The file as it is when it is small enough, otherwise scaled down and written again: as JPEG
/// when it was one or is still too heavy as PNG, else as PNG so transparency stays.
pub fn encode(path: &Path, format: ImageFormat) -> Option<Picture> {
    if fs::metadata(path).ok()?.len() > MOST_ON_DISK {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if ImageFormat::sniff(&bytes) != Some(format) {
        return None;
    }
    let (width, height) = reader(&bytes)?.into_dimensions().ok()?;
    if width.max(height) <= LONGEST_SIDE && bytes.len() <= MOST_BYTES {
        return Some(Picture {
            path: path.to_owned(),
            media_type: format.media_type(),
            data: STANDARD.encode(&bytes),
        });
    }
    let decoded = reader(&bytes)?.decode().ok()?;
    let scaled = if width.max(height) > LONGEST_SIDE {
        decoded.resize(LONGEST_SIDE, LONGEST_SIDE, FilterType::Triangle)
    } else {
        decoded
    };
    if format != ImageFormat::Jpeg
        && let Some(png) = png(&scaled).filter(|png| png.len() <= MOST_BYTES)
    {
        return Some(Picture {
            path: path.to_owned(),
            media_type: ImageFormat::Png.media_type(),
            data: STANDARD.encode(png),
        });
    }
    let jpeg = jpeg(&scaled)?;
    (jpeg.len() <= MOST_BYTES).then(|| Picture {
        path: path.to_owned(),
        media_type: ImageFormat::Jpeg.media_type(),
        data: STANDARD.encode(jpeg),
    })
}

fn reader(bytes: &[u8]) -> Option<ImageReader<Cursor<&[u8]>>> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODE_MEMORY);
    reader.limits(limits);
    Some(reader)
}

fn png(picture: &DynamicImage) -> Option<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn jpeg(picture: &DynamicImage) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&DynamicImage::ImageRgb8(picture.to_rgb8()))
        .ok()?;
    Some(out)
}
