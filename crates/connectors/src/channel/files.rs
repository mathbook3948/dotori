//! The files the owner and the assistant send on chat channels. A file the owner sends is
//! fetched into the attachments folder and handed on by its path, as a file sent from a window
//! is. A file the assistant sends is read from its path when it goes. Each channel says how its
//! files are fetched and posted, and the size limits are the channel's own.

use std::fmt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use dotori_core::BoxFuture;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Attachment;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Missed;
use dotori_core::message::Place;
use dotori_document::kept;
use dotori_link::window::CARRIED_MOST;
use dotori_link::window::Carried;
use reqwest::RequestBuilder;
use reqwest::header::CONTENT_TYPE;
use reqwest::multipart::Part;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio::time;

use crate::attachment;

/// The largest file fetched, which is also the largest Slack takes.
pub(crate) const MOST: u64 = 1 << 30;
const IDLE: Duration = Duration::from_secs(60);
const FALLBACK: &str = "file";

/// A file sent with a message, and how to fetch it, or why it cannot be.
pub(crate) struct Offered {
    /// The file's name as the sender's app showed it.
    pub(crate) name: String,
    pub(crate) size: Option<u64>,
    /// The request that fetches the file, made only once the message's turn comes, since
    /// some channels must be asked for it first.
    pub(crate) from: BoxFuture<'static, Result<RequestBuilder, String>>,
    /// Why a web page came back instead of the file, for a channel that answers a fetch it does
    /// not allow with its sign-in page.
    pub(crate) page_means: Option<&'static str>,
}

impl Offered {
    /// A file fetched with `from` as it is, or never, with the reason.
    pub(crate) fn ready(
        name: String,
        size: Option<u64>,
        from: Result<RequestBuilder, String>,
    ) -> Self {
        Self {
            name,
            size,
            from: Box::pin(async move { from }),
            page_means: None,
        }
    }
}

impl fmt::Debug for Offered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Offered")
            .field("name", &self.name)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// A message the owner sent on a channel, before its files are fetched.
#[derive(Debug)]
pub(crate) struct Arrival {
    pub(crate) id: ExternalMessageId,
    pub(crate) place: Place,
    pub(crate) sender_id: ExternalUserId,
    pub(crate) sender_name: String,
    pub(crate) audience: Audience,
    pub(crate) text: String,
    pub(crate) files: Vec<Offered>,
    /// When the owner said it, for a message heard late.
    pub(crate) at: Option<SystemTime>,
}

/// Fetches the files of the messages a channel hears, one message at a time in the order heard,
/// and hands each message on once its files are in. The channel keeps reading meanwhile, so a
/// long fetch does not stall its connection.
#[derive(Debug)]
pub(crate) struct Arrivals {
    queue: mpsc::UnboundedSender<Arrival>,
}

impl Arrivals {
    /// Starts handing messages to `inbox`. It stops once the inbox closes or this is dropped
    /// and every waiting message is handed on.
    pub(crate) fn start(inbox: Arc<dyn Inbox>) -> Self {
        let (queue, mut waiting) = mpsc::unbounded_channel::<Arrival>();
        tokio::spawn(async move {
            while let Some(arrival) = waiting.recv().await {
                let (fetched, missed) = fetch(arrival.files).await;
                let Ok(content) = Content::received(arrival.text, fetched, missed) else {
                    continue;
                };
                let incoming = Incoming {
                    id: arrival.id,
                    place: arrival.place,
                    sender_id: arrival.sender_id,
                    sender_name: arrival.sender_name,
                    content,
                    audience: arrival.audience,
                    at: arrival.at,
                    pc: None,
                    topic: None,
                };
                if inbox.push(incoming).await.is_err() {
                    return;
                }
            }
        });
        Self { queue }
    }

    /// Hands `arrival` on after the messages before it, without waiting, so the channel keeps
    /// reading while files are fetched. Fails once the inbox has closed.
    pub(crate) fn push(&self, arrival: Arrival) -> Result<(), InboxClosedError> {
        self.queue.send(arrival).map_err(|_| InboxClosedError)
    }
}

/// Fetches each file into the attachments folder, in order. A file that cannot be fetched is
/// named with the reason instead.
pub(crate) async fn fetch(offered: Vec<Offered>) -> (Vec<Attachment>, Vec<Missed>) {
    let mut fetched = Vec::new();
    let mut missed = Vec::new();
    for offer in offered {
        let Offered {
            name,
            size,
            from,
            page_means,
        } = offer;
        let result = if size.is_some_and(|size| size > MOST) {
            Err(too_large())
        } else {
            match from.await {
                Ok(request) => fetch_one(&name, request, page_means).await,
                Err(reason) => Err(reason),
            }
        };
        match result {
            Ok(file) => fetched.push(file),
            Err(reason) => missed.push(Missed { name, size, reason }),
        }
    }
    (fetched, missed)
}

fn too_large() -> String {
    format!("it is larger than the {} dotori fetches", megabytes(MOST))
}

async fn fetch_one(
    name: &str,
    request: RequestBuilder,
    page_means: Option<&'static str>,
) -> Result<Attachment, String> {
    let work = attachment::attachments_folder()
        .and_then(Path::parent)
        .ok_or_else(|| String::from("this PC keeps no folder for received files"))?
        .to_path_buf();
    let mut response = time::timeout(IDLE, request.send())
        .await
        .map_err(|_| String::from("the channel did not answer"))?
        .map_err(|error| format!("it could not be fetched: {}", error.without_url()))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("the channel answered {status} when it was fetched"));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MOST)
    {
        return Err(too_large());
    }
    let page = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"));
    let (stem, extension) = kept::split(name, FALLBACK);
    if let Some(reason) = page_means
        && page
        && !matches!(extension.as_str(), "html" | "htm")
    {
        return Err(reason.to_owned());
    }
    let (partial, file) = tokio::task::spawn_blocking(move || {
        kept::create(&work, kept::ATTACHMENTS, &stem, &extension)
            .map(|(path, file)| (Partial(Some(path)), file))
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| format!("it could not be saved: {error}"))?;
    write(&mut response, tokio::fs::File::from_std(file)).await?;
    let described = partial.0.clone().expect("not yet kept");
    let attachment = tokio::task::spawn_blocking(move || attachment::describe(&described))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("it was saved but could not be read back: {error}"))?;
    partial.keep();
    Ok(attachment)
}

/// Keeps the files a window on another device carried over in one message, in the attachments
/// folder, as the files a chat channel sends are kept. The answer has one entry per file, in the
/// order they came, and `None` for one that was not kept. A message whose files come to more
/// than [`CARRIED_MOST`] bytes keeps none of them, and a file that is not base64 is passed over.
pub(crate) fn keep_carried(carried: Vec<Carried>) -> Vec<Option<Attachment>> {
    let count = carried.len();
    let decoded: Vec<Option<(String, Vec<u8>)>> = carried
        .into_iter()
        .map(|file| Some((file.name, BASE64.decode(file.data).ok()?)))
        .collect();
    let size: usize = decoded.iter().flatten().map(|(_, bytes)| bytes.len()).sum();
    let work = attachment::attachments_folder().and_then(Path::parent);
    let Some(work) = work.filter(|_| size <= CARRIED_MOST) else {
        return vec![None; count];
    };
    decoded
        .into_iter()
        .map(|file| file.and_then(|(name, bytes)| keep_one(work, &name, &bytes).ok()))
        .collect()
}

/// The files among `sent` that this PC keeps in its attachments folder, whole, for another PC to
/// keep with [`keep`]. The answer has one entry per file, in order, and `None` for
/// one that has a home of its own on this PC, that cannot be read, or that would take the message
/// past [`CARRIED_MOST`] bytes.
pub fn carry(sent: &[Attachment]) -> Vec<Option<Carried>> {
    let mut room = CARRIED_MOST as u64;
    sent.iter()
        .map(|file| {
            let path = Path::new(&file.path);
            if file.pc.is_some()
                || path.parent() != attachment::attachments_folder()
                || file.size > room
            {
                return None;
            }
            let mut bytes = Vec::new();
            let opened = std::fs::File::open(path).ok()?;
            std::io::Read::read_to_end(&mut std::io::Read::take(opened, room + 1), &mut bytes)
                .ok()?;
            room = room.checked_sub(bytes.len() as u64)?;
            Some(Carried {
                name: path.file_name()?.to_string_lossy().into_owned(),
                data: BASE64.encode(bytes),
                id: String::new(),
            })
        })
        .collect()
}

/// Keeps the files [`carry`] took from another PC, as [`keep_carried`] does, with `None` for each
/// file that did not come or was not kept.
pub fn keep(carried: Vec<Option<Carried>>) -> Vec<Option<Attachment>> {
    let came: Vec<bool> = carried.iter().map(Option::is_some).collect();
    let mut kept = keep_carried(carried.into_iter().flatten().collect()).into_iter();
    came.into_iter()
        .map(|came| if came { kept.next().flatten() } else { None })
        .collect()
}

fn keep_one(work: &Path, name: &str, bytes: &[u8]) -> std::io::Result<Attachment> {
    let (stem, extension) = kept::split(name, FALLBACK);
    let (path, mut file) = kept::create(work, kept::ATTACHMENTS, &stem, &extension)?;
    let partial = Partial(Some(path));
    std::io::Write::write_all(&mut file, bytes)?;
    file.sync_all()?;
    let attachment = attachment::describe(partial.0.as_deref().expect("not yet kept"))?;
    partial.keep();
    Ok(attachment)
}

struct Partial(Option<PathBuf>);

impl Partial {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

async fn write(response: &mut reqwest::Response, mut file: tokio::fs::File) -> Result<(), String> {
    let mut written: u64 = 0;
    loop {
        let chunk = time::timeout(IDLE, response.chunk())
            .await
            .map_err(|_| String::from("the channel stopped sending it"))?
            .map_err(|error| format!("it was cut off: {}", error.without_url()))?;
        let Some(chunk) = chunk else {
            break;
        };
        written = written.saturating_add(chunk.len() as u64);
        if written > MOST {
            return Err(too_large());
        }
        file.write_all(&chunk)
            .await
            .map_err(|error| format!("it could not be saved: {error}"))?;
    }
    file.sync_all()
        .await
        .map_err(|error| format!("it could not be saved: {error}"))
}

/// A file the assistant sends, as it is on disk now.
#[derive(Debug)]
pub(crate) struct Outgoing {
    pub(crate) path: PathBuf,
    /// The name the receiver sees: the file's own name.
    pub(crate) name: String,
    pub(crate) size: u64,
}

impl Outgoing {
    /// The file at `attachment`'s path, or why it cannot be sent.
    pub(crate) async fn of(attachment: &Attachment) -> Result<Self, Unsent> {
        let path = PathBuf::from(&attachment.path);
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| attachment.path.clone());
        let unsent = |reason: String| Unsent {
            name: name.clone(),
            reason,
        };
        let meta = dotori_reach::installed()
            .open(&path)
            .and_then(|file| file.metadata().map_err(|error| error.to_string()))
            .map_err(|error| unsent(format!("it cannot be read: {error}")))?;
        Ok(Self {
            path,
            name,
            size: meta.len(),
        })
    }

    /// Why the channel does not take this file, when it is larger than `most` bytes.
    pub(crate) fn over(&self, most: u64, channel: &str) -> Result<(), Unsent> {
        if self.size <= most {
            return Ok(());
        }
        Err(self.unsent(format!(
            "it is {}, and {channel} takes files up to {}",
            megabytes(self.size),
            megabytes(most)
        )))
    }

    /// The file as one part of a form, streamed from disk.
    pub(crate) async fn part(&self) -> Result<Part, Unsent> {
        let file = opened(&self.path)
            .map_err(|error| self.unsent(format!("it cannot be read: {error}")))?;
        Ok(Part::stream_with_length(file, self.size)
            .file_name(self.name.clone())
            .mime_str("application/octet-stream")
            .expect("a valid type"))
    }

    /// The file as a whole request body, streamed from disk.
    pub(crate) async fn body(&self) -> Result<reqwest::Body, Unsent> {
        let file = opened(&self.path)
            .map_err(|error| self.unsent(format!("it cannot be read: {error}")))?;
        Ok(reqwest::Body::from(file))
    }

    pub(crate) fn unsent(&self, reason: String) -> Unsent {
        Unsent {
            name: self.name.clone(),
            reason,
        }
    }
}

fn opened(path: &Path) -> Result<tokio::fs::File, String> {
    dotori_reach::installed()
        .open(path)
        .map(tokio::fs::File::from_std)
}

/// A file the assistant meant to send that did not go, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unsent {
    pub(crate) name: String,
    pub(crate) reason: String,
}

/// The result of delivering files: fine when every file went, and otherwise an error that names
/// each file that did not, and why.
pub(crate) fn delivered(unsent: Vec<Unsent>) -> Result<(), ChannelError> {
    if unsent.is_empty() {
        return Ok(());
    }
    let files = unsent
        .iter()
        .map(|unsent| format!("{} ({})", unsent.name, unsent.reason))
        .collect::<Vec<_>>()
        .join(", ");
    Err(ChannelError {
        detail: format!("not sent: {files}; any other file was sent"),
    })
}

/// `bytes` in megabytes rounded up, or in gigabytes when it is a whole number of them, as the
/// channels state their limits.
pub(crate) fn megabytes(bytes: u64) -> String {
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    if bytes >= GB && bytes.is_multiple_of(GB) {
        format!("{} GB", bytes / GB)
    } else {
        format!("{} MB", bytes.div_ceil(MB).max(1))
    }
}

#[cfg(test)]
#[path = "files.test.rs"]
mod tests;
