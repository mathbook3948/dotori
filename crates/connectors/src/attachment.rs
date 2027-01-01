use std::fs::File;
use std::io;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use dotori_core::message::Attachment;
use dotori_core::message::ImageFormat;
use dotori_core::message::Missed;
use dotori_core::sub_session::ResultFile;
use dotori_core::sub_session::ResultFiles;
use dotori_core::tool::Told;
use dotori_core::tool::ToolOutput;
use dotori_document::received;
use dotori_mcp::Given;
use dotori_mcp::picture;
use dotori_reach::Reach;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;

const HEAD: usize = 16;

static PASTED: OnceLock<PathBuf> = OnceLock::new();

/// Tells this process where dotori saves the pictures the owner pastes, the ones tools take and
/// the files the owner sends on a chat channel, so the daemon saves channel files there and marks
/// pictures used when it shows them to the model. Only the first call counts.
pub fn attachments_in(folder: PathBuf) {
    let _ = PASTED.set(folder);
}

pub(crate) fn attachments_folder() -> Option<&'static Path> {
    PASTED.get().map(PathBuf::as_path)
}

/// Where this PC keeps the file `name` that the sub-session run `run` left as part of its result.
pub fn result_file(run: &str, name: &str) -> Option<PathBuf> {
    let work = attachments_folder()?.parent()?;
    received::path(work, run, name)
}

/// The work folder of this test process, whose attachments folder every test shares, since a
/// process names one.
#[cfg(test)]
pub(crate) fn test_work() -> &'static Path {
    static WORK: OnceLock<PathBuf> = OnceLock::new();
    WORK.get_or_init(|| {
        let work = std::env::temp_dir().join(format!("dotori-work-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).expect("made");
        attachments_in(work.join(dotori_document::kept::ATTACHMENTS));
        work
    })
}

/// A file as the model names it: its path, and the PC it is on while the owner has more than one.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "Written")]
pub struct Named {
    pub path: String,
    pub pc: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Path(String),
    On { path: String, pc: Option<String> },
}

impl From<Written> for Named {
    fn from(written: Written) -> Self {
        let (path, pc) = match written {
            Written::Path(path) => (path, None),
            Written::On { path, pc } => (path, pc),
        };
        Self {
            path,
            pc: pc.filter(|pc| !pc.trim().is_empty()),
        }
    }
}

impl Named {
    /// The schema of one such file in a tool's input.
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Its absolute path." },
                "pc": {
                    "type": "string",
                    "description": "The name of the PC it is on. Required while the owner has more than one PC."
                }
            },
            "required": ["path"],
            "additionalProperties": false
        })
    }

    /// The file before anyone looked at it, so with nothing known of it but where it is.
    pub(crate) fn unseen(self) -> Attachment {
        Attachment {
            path: self.path,
            size: 0,
            modified_ms: 0,
            image: None,
            pc: self.pc,
        }
    }
}

/// The file at `path` as the owner sends it now. It must be an absolute path to a file.
pub fn describe(path: &Path) -> io::Result<Attachment> {
    absolute(path)?;
    described(path, File::open(path)?)
}

/// The file at `path` as the assistant names it to send, only where `reach` lets the model take
/// files from. It must be an absolute path to a file.
pub fn named(path: &Path, reach: &Reach) -> io::Result<Attachment> {
    absolute(path)?;
    let file = reach
        .open(path)
        .map_err(|refused| io::Error::new(io::ErrorKind::PermissionDenied, refused))?;
    described(path, file)
}

fn absolute(path: &Path) -> io::Result<()> {
    if path.is_absolute() {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "not an absolute path",
    ))
}

fn described(path: &Path, mut file: File) -> io::Result<Attachment> {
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

/// What a tool gave, with its pictures as files the model is shown. One that cannot be read is told
/// of as not seen.
pub async fn output(given: Given) -> ToolOutput {
    let Given { text, pictures } = given;
    let mut output = ToolOutput::from(Told::read(&text));
    if pictures.is_empty() {
        return output;
    }
    let looked = tokio::task::spawn_blocking(move || {
        pictures
            .into_iter()
            .map(|path| match describe(&path) {
                Ok(file) if file.image.is_some() => Ok(file),
                _ => Err(picture::unseen(&path)),
            })
            .collect::<Vec<_>>()
    });
    for picture in looked.await.unwrap_or_default() {
        match picture {
            Ok(file) => output.attachments.push(file),
            Err(unseen) => output.add_next(&unseen),
        }
    }
    output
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

/// A file that was sent but not fetched, as the record passes it. Field names are the file
/// format.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissedForm {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    reason: String,
}

impl MissedForm {
    pub fn of(missed: &Missed) -> Self {
        Self {
            name: missed.name.clone(),
            size: missed.size,
            reason: missed.reason.clone(),
        }
    }

    pub fn into_missed(self) -> Missed {
        Missed {
            name: self.name,
            size: self.size,
            reason: self.reason,
        }
    }
}

/// The files a sub-session left as part of its result, as the record and the PCs pass them. Field
/// names are the file format.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultFilesForm {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    kept: Vec<ResultFileForm>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    missed: Vec<MissedForm>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ResultFileForm {
    name: String,
    size: u64,
}

impl ResultFilesForm {
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty() && self.missed.is_empty()
    }

    pub fn of(files: &ResultFiles) -> Self {
        Self {
            kept: files
                .kept
                .iter()
                .map(|file| ResultFileForm {
                    name: file.name.clone(),
                    size: file.size,
                })
                .collect(),
            missed: files.missed.iter().map(MissedForm::of).collect(),
        }
    }

    pub fn into_files(self) -> ResultFiles {
        ResultFiles {
            kept: self
                .kept
                .into_iter()
                .map(|file| ResultFile {
                    name: file.name,
                    size: file.size,
                })
                .collect(),
            missed: self
                .missed
                .into_iter()
                .map(MissedForm::into_missed)
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "attachment.test.rs"]
mod tests;
