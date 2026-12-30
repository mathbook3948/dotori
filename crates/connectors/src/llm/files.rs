use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::SystemTime;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dotori_core::carried::MOST_PICTURES;
use dotori_core::carried::Room;
use dotori_core::carried::carried;
use dotori_core::carried::files_of;
use dotori_core::conversation::Entry;
use dotori_core::llm::SummaryRequest;
use dotori_core::lock::locked;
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
const MOST_HEAVY: usize = 256;
const TOUCHED_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

const _: () = assert!(
    dotori_desktop::LONG_EDGE <= LONGEST_SIDE && dotori_desktop::MOST_BYTES <= MOST_BYTES,
    "a picture of a window must reach the model as the helper made it"
);

/// The most base64 bytes of pictures one request carries, well under every provider's limit
/// on a whole request.
pub(crate) const MOST_PICTURE_BYTES: usize = 16 * 1024 * 1024;

/// How each file the owner sent or a tool made is now, by path, as the model is about to read the
/// conversation. A file missing from it was not looked at, such as one on another PC.
#[derive(Debug, Default)]
pub(crate) struct Files(HashMap<String, Now>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Now {
    /// As it was sent. Pictures carry what the model sees.
    Same(Option<Arc<Picture>>),
    /// A picture as it was sent, past the most one request shows.
    LeftOut,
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

/// Looks at every file sent or made on this PC in `conversation`, off the async threads. Only the
/// pictures a request with `room` shows are read: the newest it carries, up to [`MOST_PICTURES`]
/// and [`MOST_PICTURE_BYTES`].
pub(crate) async fn look(conversation: &[Entry], room: Room) -> Files {
    let start = carried(conversation, room).start;
    let sent: Vec<Sent> = conversation
        .iter()
        .enumerate()
        .flat_map(|(index, entry)| {
            files_of(entry).iter().map(move |file| Sent {
                file: file.clone(),
                carried: index >= start,
            })
        })
        .filter(|sent| sent.file.pc.is_none())
        .collect();
    if sent.is_empty() {
        return Files::default();
    }
    static ALBUM: Mutex<Album> = Mutex::new(Album::new());
    tokio::task::spawn_blocking(move || looked(&sent, &ALBUM, attachment::attachments_folder()))
        .await
        .unwrap_or_default()
}

/// What [`look`] finds for the main conversation a summary is asked at the end of, if any.
pub(crate) async fn look_branch(request: &SummaryRequest, room: Room) -> Files {
    match &request.branch {
        Some(branch) => look(&branch.request.conversation, room).await,
        None => Files::default(),
    }
}

struct Sent {
    file: Attachment,
    carried: bool,
}

fn looked(sent: &[Sent], album: &Mutex<Album>, kept: Option<&Path>) -> Files {
    let mut files: HashMap<String, Now> = HashMap::new();
    let mut shown = 0;
    let mut bytes = 0;
    let mut full = false;
    for Sent { file, carried } in sent.iter().rev() {
        let now = match files.get(&file.path) {
            Some(now) => now.clone(),
            None => match (unchanged(file, kept), file.image) {
                (Err(now), _) => now,
                (Ok(()), None) => Now::Same(None),
                (Ok(()), Some(_)) if full || !carried => Now::LeftOut,
                (Ok(()), Some(format)) => {
                    match picture(file, format, album, MOST_PICTURE_BYTES - bytes) {
                        Seen::Fits(picture) => Now::Same(Some(picture)),
                        Seen::TooHeavy => Now::LeftOut,
                        Seen::Unreadable => Now::Same(None),
                    }
                }
            },
        };
        match &now {
            Now::Same(Some(picture)) if *carried && !full => {
                shown += 1;
                bytes += picture.data.len();
                full = shown == MOST_PICTURES || bytes > MOST_PICTURE_BYTES;
            }
            Now::LeftOut if *carried => full = true,
            _ => {}
        }
        files.entry(file.path.clone()).or_insert(now);
    }
    Files(files)
}

fn unchanged(sent: &Attachment, kept: Option<&Path>) -> Result<(), Now> {
    let meta = fs::metadata(&sent.path)
        .ok()
        .filter(fs::Metadata::is_file)
        .ok_or(Now::Gone)?;
    if meta.len() != sent.size || attachment::modified_ms(&meta) != sent.modified_ms {
        return Err(Now::Changed);
    }
    if kept.is_some_and(|folder| Path::new(&sent.path).parent() == Some(folder)) {
        touch(Path::new(&sent.path), &meta, SystemTime::now());
    }
    Ok(())
}

fn touch(path: &Path, meta: &fs::Metadata, now: SystemTime) {
    let fresh = meta
        .accessed()
        .ok()
        .and_then(|accessed| now.duration_since(accessed).ok())
        .is_some_and(|age| age < TOUCHED_EVERY);
    if fresh {
        return;
    }
    if let Ok(file) = fs::File::options().write(true).open(path) {
        let _ = file.set_times(fs::FileTimes::new().set_accessed(now));
    }
}

type Key = (String, u64, u64);

enum Seen {
    Fits(Arc<Picture>),
    TooHeavy,
    Unreadable,
}

struct Album {
    kept: Option<HashMap<Key, (Arc<Picture>, u64)>>,
    heavy: BTreeMap<Key, usize>,
    bytes: usize,
    clock: u64,
    #[cfg(test)]
    encoded: usize,
}

impl Album {
    const fn new() -> Self {
        Self {
            kept: None,
            heavy: BTreeMap::new(),
            bytes: 0,
            clock: 0,
            #[cfg(test)]
            encoded: 0,
        }
    }

    fn get(&mut self, key: &Key) -> Option<Arc<Picture>> {
        self.clock += 1;
        let clock = self.clock;
        let (picture, used) = self.kept.as_mut()?.get_mut(key)?;
        *used = clock;
        Some(Arc::clone(picture))
    }

    fn put(&mut self, key: Key, picture: Arc<Picture>) {
        self.clock += 1;
        let size = picture.data.len();
        let kept = self.kept.get_or_insert_with(HashMap::new);
        if let Some((old, _)) = kept.insert(key, (picture, self.clock)) {
            self.bytes -= old.data.len();
        }
        self.bytes += size;
        while self.bytes > MOST_PICTURE_BYTES {
            let Some(oldest) = kept
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some((gone, _)) = kept.remove(&oldest) {
                self.bytes -= gone.data.len();
            }
        }
    }
}

fn picture(sent: &Attachment, format: ImageFormat, album: &Mutex<Album>, room: usize) -> Seen {
    let key = (sent.path.clone(), sent.size, sent.modified_ms);
    {
        let mut album = locked(album);
        if let Some(picture) = album.get(&key) {
            return if picture.data.len() <= room {
                Seen::Fits(picture)
            } else {
                Seen::TooHeavy
            };
        }
        if album.heavy.get(&key).is_some_and(|size| *size > room) {
            return Seen::TooHeavy;
        }
    }
    let Some(picture) = encode(Path::new(&sent.path), format) else {
        return Seen::Unreadable;
    };
    let mut album = locked(album);
    #[cfg(test)]
    {
        album.encoded += 1;
    }
    if picture.data.len() > room {
        if album.heavy.len() == MOST_HEAVY {
            album.heavy.clear();
        }
        album.heavy.insert(key, picture.data.len());
        return Seen::TooHeavy;
    }
    let picture = Arc::new(picture);
    album.put(key, Arc::clone(&picture));
    Seen::Fits(picture)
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
