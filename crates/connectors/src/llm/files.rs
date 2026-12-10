use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dotori_core::conversation::Entry;
use dotori_core::llm::SummaryRequest;
use dotori_core::message::Attachment;
use dotori_core::message::ImageFormat;
use image::DynamicImage;
use image::ImageReader;
use image::Limits;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

use crate::attachment;

const LONGEST_SIDE: u32 = 1568;
const MOST_BYTES: usize = 3_750_000;
const MOST_ON_DISK: u64 = 50 * 1024 * 1024;
const DECODE_MEMORY: u64 = 512 * 1024 * 1024;
const JPEG_QUALITY: u8 = 85;
const REMEMBERED: usize = 16;

type Remembered = (String, u64, u64, Arc<Picture>);

/// How each file the owner sent is now, by path, as the model is about to read the
/// conversation. A file missing from it was not looked at, such as one on another PC.
#[derive(Debug, Default)]
pub(crate) struct Files(HashMap<String, Now>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Now {
    /// As it was sent. Pictures carry what the model sees.
    Same(Option<Arc<Picture>>),
    Changed,
    Gone,
}

/// A picture ready for a request: the bytes as base64 and their media type.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Picture {
    pub(crate) media_type: &'static str,
    pub(crate) data: String,
}

impl Picture {
    pub(crate) fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.media_type, self.data)
    }
}

impl Files {
    pub(crate) fn now(&self, attachment: &Attachment) -> Option<&Now> {
        self.0.get(&attachment.path)
    }

    /// `heard` with a picture sent along at `/shot.png`, and that picture as seen now.
    #[cfg(test)]
    pub(crate) fn picture_sent(heard: Entry) -> (Entry, Self) {
        let Entry::Heard {
            thread,
            mut message,
        } = heard
        else {
            panic!("a heard message")
        };
        let shot = Attachment {
            path: String::from("/shot.png"),
            size: 3,
            modified_ms: 1,
            image: Some(ImageFormat::Png),
            pc: None,
        };
        message.content =
            dotori_core::message::Content::with_attachments(message.content.as_str(), vec![shot])
                .expect("a file");
        let picture = Picture {
            media_type: "image/png",
            data: String::from("AAAA"),
        };
        (
            Entry::Heard { thread, message },
            Self::with(vec![("/shot.png", Now::Same(Some(Arc::new(picture))))]),
        )
    }

    #[cfg(test)]
    pub(crate) fn with(entries: Vec<(&str, Now)>) -> Self {
        Self(
            entries
                .into_iter()
                .map(|(path, now)| (path.to_owned(), now))
                .collect(),
        )
    }
}

/// Looks at every file sent on this PC in `conversation`, off the async threads.
pub(crate) async fn look(conversation: &[Entry]) -> Files {
    let sent: Vec<Attachment> = conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::Heard { message, .. } => Some(message.content.attachments()),
            _ => None,
        })
        .flatten()
        .filter(|attachment| attachment.pc.is_none())
        .cloned()
        .collect();
    if sent.is_empty() {
        return Files::default();
    }
    tokio::task::spawn_blocking(move || {
        Files(
            sent.iter()
                .map(|attachment| (attachment.path.clone(), now(attachment)))
                .collect(),
        )
    })
    .await
    .unwrap_or_default()
}

/// What [`look`] finds for the main conversation a summary is asked at the end of, if any.
pub(crate) async fn look_branch(request: &SummaryRequest) -> Files {
    match &request.branch {
        Some(branch) => look(&branch.request.conversation).await,
        None => Files::default(),
    }
}

fn now(sent: &Attachment) -> Now {
    let Ok(meta) = fs::metadata(&sent.path) else {
        return Now::Gone;
    };
    if !meta.is_file() {
        return Now::Gone;
    }
    if meta.len() != sent.size || attachment::modified_ms(&meta) != sent.modified_ms {
        return Now::Changed;
    }
    Now::Same(sent.image.and_then(|format| picture(sent, format)))
}

fn picture(sent: &Attachment, format: ImageFormat) -> Option<Arc<Picture>> {
    static SEEN: Mutex<Vec<Remembered>> = Mutex::new(Vec::new());
    let seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((.., picture)) = seen.iter().find(|(path, size, modified, _)| {
        *path == sent.path && *size == sent.size && *modified == sent.modified_ms
    }) {
        return Some(Arc::clone(picture));
    }
    drop(seen);
    let picture = Arc::new(encode(Path::new(&sent.path), format)?);
    let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if seen.len() == REMEMBERED {
        seen.remove(0);
    }
    seen.push((
        sent.path.clone(),
        sent.size,
        sent.modified_ms,
        Arc::clone(&picture),
    ));
    Some(picture)
}

/// The file as it is when it is small enough, otherwise scaled down and written again: as JPEG
/// when it was one or is still too heavy as PNG, else as PNG so transparency stays.
pub(crate) fn encode(path: &Path, format: ImageFormat) -> Option<Picture> {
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
            media_type: ImageFormat::Png.media_type(),
            data: STANDARD.encode(png),
        });
    }
    let jpeg = jpeg(&scaled)?;
    (jpeg.len() <= MOST_BYTES).then(|| Picture {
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

#[cfg(test)]
#[path = "files.test.rs"]
mod tests;
