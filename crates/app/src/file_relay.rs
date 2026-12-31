//! The files that pass between the owner's PCs: what a sub-session on one PC left as part of its
//! result, for the PC that runs the main session, and what was sent in the conversation from one
//! PC, for the windows on another. A file the main session names in a call goes the same way, once
//! its PC lends it. The PC that wants files asks another for one piece of one file at a time, so
//! neither a large file nor many at once fill the line, and a line that drops and comes back goes
//! on from the same piece. A PC gives only those kinds of file, and never one its credentials or
//! dotori's own folder holds.

use std::collections::HashMap;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use dotori_connectors::attachment::modified_ms;
use dotori_connectors::channel::app::FilePiece;
use dotori_connectors::channel::app::Seeking;
use dotori_connectors::channel::app::Sought;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::record::sqlite::Past;
use dotori_core::BoxFuture;
use dotori_core::message::Attachment;
use dotori_core::message::Missed;
use dotori_core::sub_session::ResultFiles;
use dotori_document::received;
use dotori_document::received::Partial;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use sha2::Digest;
use sha2::Sha256;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time;

use crate::main_session::Linked;

const ASK: &str = "file_ask";
const PIECE: &str = "file_piece";
const PIECE_MOST: u64 = 1 << 20;
const PIECE_ASKED: u64 = 256 << 10;
const READ_MOST: u64 = 510 << 10;
const ANSWER_WAIT: Duration = Duration::from_secs(15);
const PROBE_WAIT: Duration = Duration::from_secs(5);
const TRIES: usize = 4;
const RETRY: Duration = Duration::from_secs(2);
const AGAIN_AFTER: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(3),
];
const SET: usize = 16;
pub(crate) const UNASKED_MOST: u64 = 32 << 20;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Wanted {
    /// The file at this path, which was sent in the conversation from that PC.
    Sent(String),
    /// The file `name` that the sub-session run `run` left on that PC.
    Result { run: String, name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Head {
    size: u64,
    modified_ms: u64,
}

struct Piece {
    head: Head,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotGiven {
    /// That PC has no such file to give.
    Gone,
    /// That PC is not reached now or does not answer.
    Silent,
    /// The file is not what it was when the first piece of it came.
    Changed,
    /// It could not be kept here.
    Unkept,
}

#[derive(Debug, Default)]
struct Without {
    pcs: Vec<String>,
    silent: bool,
}

type Turn = Arc<tokio::sync::Mutex<()>>;

type Asked = (String, oneshot::Sender<Result<Piece, NotGiven>>);

/// Where this PC keeps what files it gives and gets, and how its records name it.
#[derive(Clone, Debug)]
pub(crate) struct Places {
    pub(crate) work: PathBuf,
    pub(crate) record: PathBuf,
    /// The name this PC's own records carry.
    pub(crate) device: String,
    /// What the owner calls this PC.
    pub(crate) name: String,
}

/// Asks the other PCs for files and gives them the ones they may have.
pub(crate) struct FileRelay {
    places: Places,
    linked: OnceLock<Linked>,
    waiting: Mutex<HashMap<u64, Asked>>,
    next: AtomicU64,
    coming: Mutex<HashMap<String, Turn>>,
    pieces: Mutex<HashMap<String, Turn>>,
    given: Mutex<HashMap<String, PathBuf>>,
    holders: Mutex<HashMap<String, String>>,
}

impl FileRelay {
    pub(crate) fn new(places: Places) -> Arc<Self> {
        Arc::new(Self {
            places,
            linked: OnceLock::new(),
            waiting: Mutex::default(),
            next: AtomicU64::new(1),
            coming: Mutex::default(),
            pieces: Mutex::default(),
            given: Mutex::default(),
            holders: Mutex::default(),
        })
    }

    /// Links the relay to the other PCs.
    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    /// Takes in a message about a file from another PC, and says whether it was one.
    pub(crate) fn hear(self: &Arc<Self>, heard: &Heard) -> bool {
        let message = &heard.message;
        let kind = message.get("kind").and_then(Value::as_str);
        if kind != Some(ASK) && kind != Some(PIECE) {
            return false;
        }
        let Some(ask) = message.get("ask").and_then(Value::as_u64) else {
            return true;
        };
        if kind == Some(PIECE) {
            let mut waiting = self.waiting.lock().expect("unpoisoned");
            if waiting
                .get(&ask)
                .is_some_and(|(pc, _)| *pc == heard.public_key)
                && let Some((_, answer)) = waiting.remove(&ask)
            {
                let _ = answer.send(piece_of(message));
            }
            return true;
        }
        let wanted = message
            .get("file")
            .and_then(|file| Wanted::deserialize(file).ok());
        let number = |name: &str| message.get(name).and_then(Value::as_u64).unwrap_or(0);
        let (at, most) = (number("at"), number("most").min(PIECE_MOST));
        let (relay, pc) = (Arc::clone(self), heard.public_key.clone());
        tokio::task::spawn_blocking(move || {
            let piece = wanted.and_then(|wanted| relay.give(&wanted, at, most));
            let Some(linked) = relay.linked.get() else {
                return;
            };
            let mut answer = json!({ "kind": PIECE, "ask": ask });
            if let Some(piece) = piece {
                answer["head"] = json!(piece.head);
                answer["data"] = json!(BASE64.encode(piece.bytes));
            }
            linked.hub.send(&pc, answer);
        });
        true
    }

    /// Lets the linked PCs fetch the file at `path` of this PC, which the main session gives them.
    pub(crate) fn lend(&self, path: &str) {
        self.given
            .lock()
            .expect("unpoisoned")
            .insert(path.to_owned(), PathBuf::from(path));
    }

    /// Copies the file at `path` of the PC `pc`, which that PC lends or once sent, to this one.
    /// One larger than `most` stays there.
    pub(crate) async fn fetch(
        self: &Arc<Self>,
        pc: &str,
        path: &str,
        most: Option<u64>,
    ) -> Result<PathBuf, NotGiven> {
        let name = received::safe_name(name_in(path));
        self.bring(
            pc,
            &Wanted::Sent(path.to_owned()),
            &set_of(pc, path),
            &name,
            most,
        )
        .await?
        .ok_or(NotGiven::Unkept)
    }

    /// The copy kept here of `file`, as it was sent from the PC `pc`.
    pub(crate) fn has_copy(&self, pc: &str, file: &Attachment) -> Option<PathBuf> {
        let name = received::safe_name(name_in(&file.path));
        let kept = received::path(&self.places.work, &set_of(pc, &file.path), &name)?;
        let head = Head {
            size: file.size,
            modified_ms: file.modified_ms,
        };
        is_kept(&kept, head).then(|| {
            received::used(&kept);
            kept
        })
    }

    /// Whether the file `name` that the sub-session run `run` left is here.
    pub(crate) fn has_result(&self, run: &str, name: &str) -> bool {
        received::path(&self.places.work, run, name).is_none_or(|kept| kept.is_file())
    }

    /// Brings the file `name` that the sub-session run `run` left from whichever linked PC has it.
    /// One larger than `most` stays there.
    pub(crate) async fn seek_result(
        self: &Arc<Self>,
        run: &str,
        name: &str,
        most: Option<u64>,
    ) -> Option<PathBuf> {
        let linked = self.linked.get()?.hub.linked();
        let wanted = Wanted::Result {
            run: run.to_owned(),
            name: name.to_owned(),
        };
        let pcs = linked.into_iter().map(|(pc, _)| pc).collect();
        let pc = self.who_has(pcs, &wanted).await.ok()?;
        self.bring(&pc, &wanted, run, name, most)
            .await
            .ok()
            .flatten()
    }

    /// Brings the sub-session file whose place on this PC is `path` when it is not here, as after
    /// the main session moved here from the PC that got it.
    pub(crate) async fn fill_in(self: &Arc<Self>, path: &str) {
        let path = Path::new(path);
        if let Some((run, name)) = received::parts(&self.places.work, path)
            && !path.is_file()
        {
            self.seek_result(&run, &name, None).await;
        }
    }

    /// The files kept here that have the name of the file at `path`, but not that one itself.
    pub(crate) fn of_that_name(&self, path: &str) -> Vec<PathBuf> {
        let mut found = received::called(&self.places.work, &received::safe_name(name_in(path)));
        found.retain(|kept| kept != Path::new(path));
        found
    }

    /// The name this PC's own records carry.
    pub(crate) fn device(&self) -> &str {
        &self.places.device
    }

    /// Brings the files a sub-session run left on the PC `pc` here, and names each that did not
    /// come with the reason.
    pub(crate) async fn bring_results(
        self: &Arc<Self>,
        pc: &str,
        run: &str,
        files: ResultFiles,
    ) -> ResultFiles {
        let mut brought = ResultFiles {
            kept: Vec::new(),
            missed: files.missed,
        };
        let mut silent = false;
        for file in files.kept {
            let wanted = Wanted::Result {
                run: run.to_owned(),
                name: file.name.clone(),
            };
            let came = if silent {
                Err(NotGiven::Silent)
            } else {
                self.bring(pc, &wanted, run, &file.name, None).await
            };
            match came {
                Ok(_) => brought.kept.push(file),
                Err(why) => {
                    silent = why == NotGiven::Silent;
                    brought.missed.push(Missed {
                        name: file.name,
                        size: Some(file.size),
                        reason: String::from(match why {
                            NotGiven::Gone => "the PC that made it no longer has it",
                            NotGiven::Silent => "the PC that made it cannot be reached now",
                            NotGiven::Changed => "it changed while it was fetched",
                            NotGiven::Unkept => "it could not be saved here",
                        }),
                    });
                }
            }
        }
        brought
    }

    async fn bring(
        self: &Arc<Self>,
        pc: &str,
        wanted: &Wanted,
        set: &str,
        name: &str,
        most: Option<u64>,
    ) -> Result<Option<PathBuf>, NotGiven> {
        let to = received::path(&self.places.work, set, name).ok_or(NotGiven::Unkept)?;
        let head = self.ask(pc, wanted, 0, 0).await?.head;
        if is_kept(&to, head) {
            received::used(&to);
            return Ok(Some(to));
        }
        if most.is_some_and(|most| head.size > most) {
            return Ok(None);
        }
        let turn = turn_of(&self.coming, format!("{set}/{name}"));
        let _turn = turn.lock().await;
        if is_kept(&to, head) {
            return Ok(Some(to));
        }
        let (work, set, name) = (self.places.work.clone(), set.to_owned(), name.to_owned());
        let mut partial = off(move || Partial::new(&work, &set, &name)).await?;
        let mut at = 0;
        while at < head.size {
            let piece = self.ask(pc, wanted, at, PIECE_ASKED).await?;
            if piece.head != head || piece.bytes.is_empty() {
                return Err(NotGiven::Changed);
            }
            at += piece.bytes.len() as u64;
            partial = off(move || partial.write_all(&piece.bytes).map(|()| partial)).await?;
        }
        if at != head.size {
            return Err(NotGiven::Changed);
        }
        let modified = UNIX_EPOCH + Duration::from_millis(head.modified_ms);
        off(move || partial.finish(Some(modified))).await.map(Some)
    }

    async fn ask(&self, pc: &str, wanted: &Wanted, at: u64, most: u64) -> Result<Piece, NotGiven> {
        let turn = turn_of(&self.pieces, pc.to_owned());
        for tried in 0..TRIES {
            if tried > 0 {
                time::sleep(RETRY).await;
            }
            let _turn = turn.lock().await;
            match self.ask_once(pc, wanted, (at, most), ANSWER_WAIT).await {
                Err(NotGiven::Silent) => {}
                answered => return answered,
            }
        }
        Err(NotGiven::Silent)
    }

    async fn ask_once(
        &self,
        pc: &str,
        wanted: &Wanted,
        (at, most): (u64, u64),
        wait: Duration,
    ) -> Result<Piece, NotGiven> {
        let linked = self.linked.get().ok_or(NotGiven::Silent)?;
        let ask = self.next.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = oneshot::channel();
        self.waiting
            .lock()
            .expect("unpoisoned")
            .insert(ask, (pc.to_owned(), answer));
        let sent = linked.hub.send(
            pc,
            json!({ "kind": ASK, "ask": ask, "file": wanted, "at": at, "most": most }),
        );
        let piece = if sent {
            time::timeout(wait, answered).await.ok()
        } else {
            None
        };
        self.waiting.lock().expect("unpoisoned").remove(&ask);
        piece.and_then(Result::ok).unwrap_or(Err(NotGiven::Silent))
    }

    fn give(&self, wanted: &Wanted, at: u64, most: u64) -> Option<Piece> {
        let path = match wanted {
            Wanted::Result { run, name } => received::path(&self.places.work, run, name)?,
            Wanted::Sent(path) => self.sent_from_here(path)?,
        };
        self.piece_at(&path, at, most)
    }

    fn piece_at(&self, path: &Path, at: u64, most: u64) -> Option<Piece> {
        let mut file = dotori_reach::installed().open(path).ok()?;
        let meta = file.metadata().ok().filter(std::fs::Metadata::is_file)?;
        let head = Head {
            size: meta.len(),
            modified_ms: modified_ms(&meta),
        };
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(at)).ok()?;
        file.take(most).read_to_end(&mut bytes).ok()?;
        if at == 0 && path.starts_with(self.places.work.join(received::RECEIVED)) {
            received::used(path);
        }
        Some(Piece { head, bytes })
    }

    fn sent_from_here(&self, path: &str) -> Option<PathBuf> {
        if let Some(known) = self.given.lock().expect("unpoisoned").get(path) {
            return Some(known.clone());
        }
        let place = Path::new(path);
        if !place.is_absolute() {
            return None;
        }
        let meta = place.metadata().ok().filter(std::fs::Metadata::is_file)?;
        let now = (meta.len(), modified_ms(&meta));
        let sent = Past::open(&self.places.record)
            .and_then(|past| past.sent_from(&self.places.device, &self.places.name, path, now))
            .unwrap_or(false);
        sent.then(|| {
            self.given
                .lock()
                .expect("unpoisoned")
                .insert(path.to_owned(), place.to_path_buf());
            place.to_path_buf()
        })
    }

    async fn who_has(
        self: &Arc<Self>,
        pcs: Vec<String>,
        wanted: &Wanted,
    ) -> Result<String, Without> {
        let mut asked = JoinSet::new();
        for pc in pcs {
            let (relay, wanted) = (Arc::clone(self), wanted.clone());
            asked.spawn(async move {
                let answer = relay.ask_once(&pc, &wanted, (0, 0), PROBE_WAIT).await;
                (pc, answer.map(|_| ()))
            });
        }
        let mut without = Without::default();
        while let Some(answered) = asked.join_next().await {
            match answered {
                Ok((pc, Ok(()))) => return Ok(pc),
                Ok((pc, Err(why))) => {
                    without.silent |= why != NotGiven::Gone;
                    without.pcs.push(pc);
                }
                Err(_) => {}
            }
        }
        Err(without)
    }

    async fn find(self: Arc<Self>, path: String, whole: bool) -> Sought {
        if Path::new(&path).is_file() {
            return Sought::Here(path);
        }
        let Some(linked) = self.linked.get() else {
            return Sought::Gone;
        };
        let wanted = Wanted::Sent(path.clone());
        let (mut has, mut silent) = (None, false);
        let mut pcs: Vec<_> = linked.hub.linked().into_iter().map(|(pc, _)| pc).collect();
        for wait in std::iter::once(Duration::ZERO).chain(AGAIN_AFTER) {
            time::sleep(wait).await;
            if pcs.is_empty() {
                break;
            }
            match self.who_has(pcs, &wanted).await {
                Ok(pc) => {
                    has = Some(pc);
                    break;
                }
                Err(without) => (pcs, silent) = (without.pcs, without.silent),
            }
        }
        let name = received::safe_name(name_in(&path));
        let Some(pc) = has else {
            return match self.brought(linked, &path) {
                Some(kept) => {
                    received::used(&kept);
                    Sought::Here(kept.to_string_lossy().into_owned())
                }
                None if silent => Sought::Elsewhere,
                None => Sought::Gone,
            };
        };
        let most = (!whole).then_some(UNASKED_MOST);
        let set = set_of(&pc, &path);
        for wait in std::iter::once(Duration::ZERO).chain(AGAIN_AFTER) {
            time::sleep(wait).await;
            match self.bring(&pc, &wanted, &set, &name, most).await {
                Ok(Some(kept)) => return Sought::Here(kept.to_string_lossy().into_owned()),
                Err(NotGiven::Changed | NotGiven::Unkept) => {}
                Ok(None) | Err(NotGiven::Gone | NotGiven::Silent) => break,
            }
        }
        Sought::Elsewhere
    }
}

impl FileRelay {
    fn brought(&self, linked: &Linked, path: &str) -> Option<PathBuf> {
        let name = received::safe_name(name_in(path));
        linked
            .hub
            .approved()
            .into_iter()
            .filter_map(|pc| received::path(&self.places.work, &set_of(&pc, path), &name))
            .find(|kept| kept.is_file())
    }

    async fn read_sent(self: Arc<Self>, path: String, at: u64) -> Option<Piece> {
        let wanted = Wanted::Sent(path.clone());
        let holder = self.holders.lock().expect("unpoisoned").get(&path).cloned();
        if at > 0
            && let Some(pc) = holder
        {
            return self.ask(&pc, &wanted, at, READ_MOST).await.ok();
        }
        let mut pcs = self.linked.get().map_or_else(Vec::new, |linked| {
            linked.hub.linked().into_iter().map(|(pc, _)| pc).collect()
        });
        for wait in std::iter::once(Duration::ZERO).chain(AGAIN_AFTER) {
            time::sleep(wait).await;
            let (relay, own) = (Arc::clone(&self), wanted.clone());
            let given = tokio::task::spawn_blocking(move || relay.give(&own, at, READ_MOST)).await;
            if let Ok(Some(piece)) = given {
                return Some(piece);
            }
            match self.who_has(pcs, &wanted).await {
                Ok(pc) => {
                    let piece = self.ask(&pc, &wanted, at, READ_MOST).await.ok()?;
                    self.holders.lock().expect("unpoisoned").insert(path, pc);
                    return Some(piece);
                }
                Err(without) if without.pcs.is_empty() && !Path::new(&path).is_file() => break,
                Err(without) => pcs = without.pcs,
            }
        }
        let kept = self.brought(self.linked.get()?, &path)?;
        tokio::task::spawn_blocking(move || self.piece_at(&kept, at, READ_MOST))
            .await
            .ok()
            .flatten()
    }
}

impl Seeking for FileRelay {
    fn read(self: Arc<Self>, path: String, at: u64) -> BoxFuture<'static, Option<FilePiece>> {
        Box::pin(async move {
            self.read_sent(path, at).await.map(|piece| FilePiece {
                size: piece.head.size,
                modified_ms: piece.head.modified_ms,
                bytes: piece.bytes,
            })
        })
    }

    fn seek(self: Arc<Self>, path: String, whole: bool) -> BoxFuture<'static, Sought> {
        Box::pin(self.find(path, whole))
    }

    fn reach(&self) -> Option<watch::Receiver<()>> {
        self.linked.get().map(|linked| linked.hub.arrivals())
    }
}

fn turn_of(turns: &Mutex<HashMap<String, Turn>>, key: String) -> Turn {
    let mut turns = turns.lock().expect("unpoisoned");
    turns.retain(|_, turn| Arc::strong_count(turn) > 1);
    Arc::clone(turns.entry(key).or_default())
}

async fn off<T: Send + 'static>(
    work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, NotGiven> {
    tokio::task::spawn_blocking(work)
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or(NotGiven::Unkept)
}

fn is_kept(path: &Path, head: Head) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| {
        meta.is_file() && meta.len() == head.size && modified_ms(&meta) == head.modified_ms
    })
}

fn piece_of(message: &Value) -> Result<Piece, NotGiven> {
    let head = message
        .get("head")
        .and_then(|head| Head::deserialize(head).ok());
    let bytes = message
        .get("data")
        .and_then(Value::as_str)
        .and_then(|data| BASE64.decode(data).ok());
    match (head, bytes) {
        (Some(head), Some(bytes)) => Ok(Piece { head, bytes }),
        _ => Err(NotGiven::Gone),
    }
}

/// The last part of `path`, which may be written as any system writes it.
pub(crate) fn name_in(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn set_of(pc: &str, path: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(pc.as_bytes());
    hash.update([0]);
    hash.update(path.as_bytes());
    dotori_link::hex(&hash.finalize()[..SET])
}

#[cfg(test)]
#[path = "file_relay.test.rs"]
mod tests;
