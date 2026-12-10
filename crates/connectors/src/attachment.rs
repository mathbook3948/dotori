use std::fs::File;
use std::io;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use dotori_core::message::Attachment;
use dotori_core::message::ImageFormat;
use serde::Deserialize;
use serde::Serialize;

const HEAD: usize = 16;

static PASTED: OnceLock<PathBuf> = OnceLock::new();

/// Tells this process where dotori saves the pictures the owner pastes and the ones tools take,
/// so the daemon marks them used when it shows them to the model. Only the first call counts.
pub fn attachments_in(folder: PathBuf) {
    let _ = PASTED.set(folder);
}

pub(crate) fn attachments_folder() -> Option<&'static Path> {
    PASTED.get().map(PathBuf::as_path)
}

/// The file at `path` as the owner sends it now. It must be an absolute path to a file.
pub fn describe(path: &Path) -> io::Result<Attachment> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not an absolute path",
        ));
    }
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    let mut head = Vec::with_capacity(HEAD);
    (&mut file).take(HEAD as u64).read_to_end(&mut head)?;
    Ok(Attachment {
        path: path.to_string_lossy().into_owned(),
        size: meta.len(),
        modified_ms: modified_ms(&meta),
        image: ImageFormat::sniff(&head),
        pc: None,
    })
}

/// When the file was last changed, in milliseconds since the Unix epoch, or 0 where the system
/// does not say.
pub fn modified_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// An attachment as the record and the PCs pass it. Field names are the file format.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentForm {
    path: String,
    size: u64,
    modified_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<ImageForm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pc: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ImageForm {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl AttachmentForm {
    pub fn of(attachment: &Attachment) -> Self {
        Self {
            path: attachment.path.clone(),
            size: attachment.size,
            modified_ms: attachment.modified_ms,
            image: attachment.image.map(|format| match format {
                ImageFormat::Png => ImageForm::Png,
                ImageFormat::Jpeg => ImageForm::Jpeg,
                ImageFormat::Gif => ImageForm::Gif,
                ImageFormat::Webp => ImageForm::Webp,
            }),
            pc: attachment.pc.clone(),
        }
    }

    pub fn into_attachment(self) -> Attachment {
        Attachment {
            path: self.path,
            size: self.size,
            modified_ms: self.modified_ms,
            image: self.image.map(|format| match format {
                ImageForm::Png => ImageFormat::Png,
                ImageForm::Jpeg => ImageFormat::Jpeg,
                ImageForm::Gif => ImageFormat::Gif,
                ImageForm::Webp => ImageFormat::Webp,
            }),
            pc: self.pc,
        }
    }
}

#[cfg(test)]
#[path = "attachment.test.rs"]
mod tests;
