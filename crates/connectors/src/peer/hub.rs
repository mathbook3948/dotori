//! Keeps this PC linked to every approved PC it can reach. It listens for the others, dials those
//! whose address it knows, keeps one line per PC, and shares the book of approved PCs. Messages
//! other than its own reach the caller as `Heard`.

use std::collections::HashMap;
use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::sync::mpsc;
use tokio::time;

use crate::peer::Book;
use crate::peer::Code;
use crate::peer::Identity;
use crate::peer::Invite;
use crate::peer::KEY;
use crate::peer::Peer;
use crate::peer::SECRET;
use crate::peer::hex;
use crate::peer::now;
use crate::peer::unhex;
use crate::peer::wire;
use crate::peer::wire::Hello;
use crate::peer::wire::Line;
use crate::peer::wire::Outbox;
use crate::peer::wire::Refused;
use crate::peer::wire::Start;

const DIAL_TICK: Duration = Duration::from_millis(500);
const REDIAL_FIRST: Duration = Duration::from_secs(2);
const REDIAL_LONGEST: Duration = Duration::from_secs(60);
const STEADY: Duration = Duration::from_secs(60);
const BOOK_EVERY: u32 = 10;
const DIAL_WAIT: Duration = Duration::from_secs(5);
const BOOK: &str = "book";
const GREETING: usize = 16;

/// Where this PC keeps what the hub needs, and how the others reach it.
#[derive(Clone, Debug)]
pub struct HubConfig {
    pub identity: Identity,
    pub device: String,
    pub name: String,
    pub address: Option<String>,
    pub listen: Option<SocketAddr>,
    pub keep: Arc<dyn Keep>,
}

/// Where this PC keeps what the hub needs between runs: the book of approved PCs, the invite it
/// handed out, and which PCs are linked now, for the settings window. Other processes of this PC
/// read and change them too.
pub trait Keep: Send + Sync + std::fmt::Debug {
    /// The book of approved PCs, empty before the first.
    fn book(&self) -> Result<Book, String>;

    /// Changes the book with `edit` while no other process changes it. Gives the book when
    /// `edit` says it changed.
    fn edit_book(&self, edit: &mut dyn FnMut(&mut Book) -> bool) -> Result<Option<Book>, String>;

    /// The invite this PC handed out, while there is one.
    fn invite(&self) -> Option<Invite>;

    /// Keeps `invite` in place of any other.
    fn put_invite(&self, invite: &Invite) -> Result<(), String>;

    /// Hands out a new invite, good until `until`, and gives its secret for the code.
    fn open_invite(&self, until: u64) -> Result<Secret<[u8; SECRET]>, String> {
        let (invite, secret) = Invite::new(until)?;
        self.put_invite(&invite)?;
        Ok(secret)
    }

    /// Drops the invite, once a PC joined with it or the owner took it back.
    fn close_invite(&self);

    /// Which PCs were linked when the hub last said.
    fn seen(&self) -> Seen;

    /// Keeps `seen` in place of what was there. Only the hub writes it, so it is replaced whole.
    fn keep_seen(&self, seen: &Seen) -> Result<(), String>;
}

/// A [`Keep`] that lasts only as long as the process, for a PC that keeps nothing between runs.
#[derive(Debug, Default)]
pub struct KeptInMemory {
    book: Mutex<Book>,
    invite: Mutex<Option<Invite>>,
    seen: Mutex<Seen>,
}

impl Keep for KeptInMemory {
    fn book(&self) -> Result<Book, String> {
        Ok(self.book.lock().expect("unpoisoned").clone())
    }

    fn edit_book(&self, edit: &mut dyn FnMut(&mut Book) -> bool) -> Result<Option<Book>, String> {
        let mut book = self.book.lock().expect("unpoisoned");
        Ok(edit(&mut book).then(|| book.clone()))
    }

    fn invite(&self) -> Option<Invite> {
        self.invite.lock().expect("unpoisoned").clone()
    }

    fn put_invite(&self, invite: &Invite) -> Result<(), String> {
        *self.invite.lock().expect("unpoisoned") = Some(invite.clone());
        Ok(())
    }

    fn close_invite(&self) {
        *self.invite.lock().expect("unpoisoned") = None;
    }

    fn seen(&self) -> Seen {
        self.seen.lock().expect("unpoisoned").clone()
    }

    fn keep_seen(&self, seen: &Seen) -> Result<(), String> {
        self.seen.lock().expect("unpoisoned").clone_from(seen);
        Ok(())
    }
}

/// A message from another PC.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub public_key: String,
    pub device: String,
    pub message: Value,
}

/// Which PCs are linked now and when each was last linked or lost, for the settings window.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    #[serde(default)]
    pub peers: HashMap<String, SeenPeer>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenPeer {
    pub state: LinkState,
    pub at: u64,
}

/// How the line to a PC last stood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    Linked,
    #[default]
    Dropped,
    /// The PC answered but runs another version of dotori, so they do not link.
    OtherVersion,
}

const LINK_STATES: [(LinkState, &str); 3] = [
    (LinkState::Linked, "linked"),
    (LinkState::Dropped, "dropped"),
    (LinkState::OtherVersion, "other_version"),
];

impl LinkState {
    /// The word a store keeps for the state.
    pub fn code(self) -> &'static str {
        LINK_STATES
            .iter()
            .find(|(state, _)| *state == self)
            .map_or("dropped", |(_, code)| code)
    }

    /// The state a store kept as `code`.
    pub fn from_code(code: &str) -> Option<Self> {
        LINK_STATES
            .iter()
            .find(|(_, known)| *known == code)
            .map(|(state, _)| *state)
    }
}

#[derive(Debug)]
struct Linked {
    id: u64,
    dialed_by: [u8; KEY],
    device: String,
    outbox: Outbox,
}

impl Drop for Linked {
    fn drop(&mut self) {
        self.outbox.hang_up();
    }
}

#[derive(Clone, Copy, Debug)]
struct Redial {
    wait: Duration,
    at: time::Instant,
}

impl Redial {
    fn after(previous: Option<Self>, now: time::Instant, random: u64) -> Self {
        let wait = previous.map_or(REDIAL_FIRST, |previous| {
            previous.wait.saturating_mul(2).min(REDIAL_LONGEST)
        });
        Self {
            wait,
            at: now + spread(wait, random),
        }
    }
}

fn spread(wait: Duration, random: u64) -> Duration {
    let half = wait / 2;
    let room = u64::try_from(half.as_nanos()).unwrap_or(u64::MAX);
    half + Duration::from_nanos(random % room.saturating_add(1))
}

/// The lines to the other PCs.
#[derive(Debug)]
pub struct Hub {
    config: HubConfig,
    own: String,
    lines: Mutex<HashMap<String, Linked>>,
    dialing: Mutex<HashSet<String>>,
    redials: Mutex<HashMap<(String, String), Redial>>,
    seen: Mutex<Seen>,
    heard: mpsc::UnboundedSender<Heard>,
    next: AtomicU64,
    listening: Mutex<Option<(SocketAddr, tokio::task::AbortHandle)>>,
    address: Mutex<Option<String>>,
    kept: Mutex<Book>,
    shared: Mutex<Option<Book>>,
    joining: AtomicBool,
}

impl Hub {
    /// Starts listening, if `listen` is set, and dialing the approved PCs.
    pub async fn start(
        config: HubConfig,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Heard>), String> {
        let mut seen = config.keep.seen();
        for peer in seen.peers.values_mut() {
            if peer.state == LinkState::Linked {
                peer.state = LinkState::Dropped;
            }
        }
        let (heard, hearing) = mpsc::unbounded_channel();
        let hub = Arc::new(Self {
            own: hex(&config.identity.public),
            address: Mutex::new(config.address.clone()),
            config,
            lines: Mutex::new(HashMap::new()),
            dialing: Mutex::new(HashSet::new()),
            redials: Mutex::new(HashMap::new()),
            seen: Mutex::new(seen),
            heard,
            next: AtomicU64::new(1),
            listening: Mutex::new(None),
            kept: Mutex::new(Book::default()),
            shared: Mutex::new(None),
            joining: AtomicBool::new(false),
        });
        let _ = hub.write_seen();
        if let Some(address) = hub.config.listen {
            hub.listen_at(address).await?;
        }
        tokio::spawn(Arc::clone(&hub).dial_all());
        Ok((hub, hearing))
    }

    /// Queues `message` for the PC with `key` without waiting, and says whether it was queued. A
    /// PC too far behind to take it is unlinked, so it links again and gets whole copies.
    pub fn send(&self, key: &str, message: Value) -> bool {
        let Some(message) = encoded(&message) else {
            return false;
        };
        let mut lines = self.lines.lock().expect("unpoisoned");
        let Some(line) = lines.get(key) else {
            return false;
        };
        if line.outbox.put(message) {
            return true;
        }
        lines.remove(key);
        false
    }

    /// Queues `message` for the PC with `key` only while that PC's queue has `room` bytes for it,
    /// and says whether it was queued. A message left out never unlinks the PC.
    pub fn offer(&self, key: &str, message: &Value, room: usize) -> bool {
        let Some(message) = encoded(message) else {
            return false;
        };
        self.lines
            .lock()
            .expect("unpoisoned")
            .get(key)
            .is_some_and(|line| line.outbox.offer(message, room))
    }

    /// Queues `message` for every linked PC without waiting. A PC too far behind to take it is
    /// unlinked, as with `send`.
    pub fn broadcast(&self, message: &Value) {
        let Some(message) = encoded(message) else {
            return;
        };
        self.lines
            .lock()
            .expect("unpoisoned")
            .retain(|_, line| line.outbox.put(Arc::clone(&message)));
    }

    /// What the owner calls the PC with `key`, this one included.
    pub fn name_of(&self, key: &str) -> String {
        if key == self.own {
            return self.config.name.clone();
        }
        self.book()
            .find(key)
            .map(|peer| {
                if peer.name.trim().is_empty() {
                    format!("PC {}", peer.device.get(..6).unwrap_or(&peer.device))
                } else {
                    peer.name.clone()
                }
            })
            .unwrap_or_else(|| format!("PC {}", key.get(..6).unwrap_or(key)))
    }

    /// This PC's key, as the others know it.
    pub fn own(&self) -> &str {
        &self.own
    }

    /// The keys of every PC the owner approved, linked now or not.
    pub fn approved(&self) -> Vec<String> {
        self.book()
            .peers
            .into_iter()
            .map(|peer| peer.public_key)
            .filter(|key| *key != self.own)
            .collect()
    }

    /// The keys of every PC the owner took away.
    pub fn removed(&self) -> Vec<String> {
        self.book()
            .removed
            .into_iter()
            .map(|removed| removed.public_key)
            .collect()
    }

    /// Where this PC listens for the others, if it does.
    pub fn listening(&self) -> Option<SocketAddr> {
        self.listening
            .lock()
            .expect("unpoisoned")
            .as_ref()
            .map(|(address, _)| *address)
    }

    /// Starts listening at `address` unless this PC listens already, as when the owner lets the
    /// others reach it while dotori runs, and says where it listens.
    pub async fn listen_at(self: &Arc<Self>, address: SocketAddr) -> Result<SocketAddr, String> {
        if let Some(listening) = self.listening() {
            return Ok(listening);
        }
        let listener = TcpListener::bind(address)
            .await
            .map_err(|error| format!("cannot listen on {address}: {error}"))?;
        let bound = listener.local_addr().map_err(|error| error.to_string())?;
        let mut listening = self.listening.lock().expect("unpoisoned");
        if let Some((address, _)) = listening.as_ref() {
            return Ok(*address);
        }
        let accepting = tokio::spawn(Arc::clone(self).listen(listener));
        *listening = Some((bound, accepting.abort_handle()));
        Ok(bound)
    }

    /// Stops taking new PCs and joins, as when the owner no longer lets the others reach this
    /// one. The PCs linked now stay linked.
    pub fn stop_listening(&self) {
        if let Some((_, accepting)) = self.listening.lock().expect("unpoisoned").take() {
            accepting.abort();
        }
    }

    /// The keys and names of the PCs linked now.
    pub fn linked(&self) -> Vec<(String, String)> {
        self.lines
            .lock()
            .expect("unpoisoned")
            .iter()
            .map(|(key, line)| (key.clone(), line.device.clone()))
            .collect()
    }

    /// Ends every line now, so each PC links again. A line from before a sleep can look alive
    /// here long after the other PC gave up on it.
    pub fn hang_up_all(&self) {
        for line in self.lines.lock().expect("unpoisoned").values() {
            line.outbox.hang_up();
        }
    }

    /// The number of the link to the PC with `key` while it is linked. A PC that links again gets
    /// a new number, so a caller can tell a link that dropped and came back from one that held.
    pub fn line_of(&self, key: &str) -> Option<u64> {
        self.lines
            .lock()
            .expect("unpoisoned")
            .get(key)
            .map(|line| line.id)
    }

    fn hello(&self) -> Hello {
        Hello {
            device: self.config.device.clone(),
            name: self.config.name.clone(),
            address: self.address.lock().expect("unpoisoned").clone(),
        }
    }

    /// The address this PC gives the others to reach it at now.
    pub fn address(&self) -> Option<String> {
        self.address.lock().expect("unpoisoned").clone()
    }

    /// Changes the address this PC gives the others to reach it at, from the next PC it links
    /// with, as when the owner lets the others reach it or stops them.
    pub fn set_address(&self, address: Option<String>) {
        *self.address.lock().expect("unpoisoned") = address;
    }

    fn book(&self) -> Book {
        let mut kept = self.kept.lock().expect("unpoisoned");
        match self.config.keep.book() {
            Ok(book) => {
                kept.clone_from(&book);
                book
            }
            Err(error) => {
                eprintln!("dotori: {error}");
                kept.clone()
            }
        }
    }

    fn edit_book(&self, edit: impl FnOnce(&mut Book) -> bool) -> Option<Book> {
        let mut kept = self.kept.lock().expect("unpoisoned");
        let mut edit = Some(edit);
        let mut last = None;
        let edited = self.config.keep.edit_book(&mut |book| {
            let changed = edit.take().is_some_and(|edit| edit(book));
            last = Some(book.clone());
            changed
        });
        if let Some(last) = last {
            *kept = last;
        }
        match edited {
            Ok(book) => book,
            Err(error) => {
                eprintln!("dotori: the book of PCs is left alone: {error}");
                None
            }
        }
    }

    fn share_changed(&self, book: &Book, except: Option<&str>) {
        {
            let mut shared = self.shared.lock().expect("unpoisoned");
            if shared.as_ref() == Some(book) {
                return;
            }
            *shared = Some(book.clone());
        }
        let Some(message) = encoded(&json!({ "kind": BOOK, "book": book })) else {
            return;
        };
        self.lines.lock().expect("unpoisoned").retain(|key, line| {
            Some(key.as_str()) == except || line.outbox.put(Arc::clone(&message))
        });
    }

    async fn listen(self: Arc<Self>, listener: TcpListener) {
        let greeting = Arc::new(Semaphore::new(GREETING));
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let Ok(turn) = Arc::clone(&greeting).try_acquire_owned() else {
                drop(stream);
                continue;
            };
            let hub = Arc::clone(&self);
            tokio::spawn(async move {
                let book = hub.book();
                let took = AtomicBool::new(false);
                let invite = || {
                    if hub.joining.swap(true, Ordering::SeqCst) {
                        return None;
                    }
                    took.store(true, Ordering::SeqCst);
                    hub.config
                        .keep
                        .invite()
                        .and_then(|invite| invite.open(now()))
                };
                let answered = wire::answer(
                    stream,
                    &hub.config.identity,
                    |key| book.find(&hex(key)).is_some(),
                    invite,
                    &hub.hello(),
                )
                .await;
                drop(turn);
                if let Ok((line, Start::Join(_))) = &answered {
                    hub.welcome(line);
                }
                if took.load(Ordering::SeqCst) {
                    hub.joining.store(false, Ordering::SeqCst);
                }
                match answered {
                    Ok((_, Start::Join(_))) => {}
                    Ok((line, Start::Link)) => {
                        let dialer = line.public_key;
                        hub.take(line, dialer).await;
                    }
                    Err(Refused::OtherVersion { public_key, .. }) => {
                        let key = hex(&public_key);
                        if book.find(&key).is_some() {
                            hub.mark(&key, LinkState::OtherVersion);
                        }
                    }
                    Err(Refused::Failed(_)) => {}
                }
            });
        }
    }

    fn welcome(&self, line: &Line) {
        self.config.keep.close_invite();
        let peer = Peer {
            device: line.hello.device.clone(),
            name: line.hello.name.clone(),
            public_key: hex(&line.public_key),
            address: line.hello.address.clone(),
            since: now(),
        };
        if let Some(book) = self.edit_book(|book| book.approve(peer)) {
            self.share_changed(&book, None);
        }
    }

    async fn dial_all(self: Arc<Self>) {
        let mut every = time::interval(DIAL_TICK);
        let mut ticks = 0_u32;
        loop {
            every.tick().await;
            ticks = ticks.wrapping_add(1);
            let book = if ticks % BOOK_EVERY == 1 {
                let book = self.book();
                self.drop_unapproved(&book);
                self.share_changed(&book, None);
                book
            } else {
                self.kept.lock().expect("unpoisoned").clone()
            };
            self.redials
                .lock()
                .expect("unpoisoned")
                .retain(|(key, address), _| {
                    book.find(key)
                        .is_some_and(|peer| peer.address.as_deref() == Some(address.as_str()))
                });
            let now = time::Instant::now();
            for peer in &book.peers {
                let Some(address) = peer.address.clone() else {
                    continue;
                };
                if peer.public_key == self.own
                    || self
                        .lines
                        .lock()
                        .expect("unpoisoned")
                        .contains_key(&peer.public_key)
                    || self
                        .redials
                        .lock()
                        .expect("unpoisoned")
                        .get(&(peer.public_key.clone(), address.clone()))
                        .is_some_and(|redial| redial.at > now)
                    || !self
                        .dialing
                        .lock()
                        .expect("unpoisoned")
                        .insert(peer.public_key.clone())
                {
                    continue;
                }
                let hub = Arc::clone(&self);
                let key = peer.public_key.clone();
                tokio::spawn(async move {
                    if !hub.dial(&key, &address).await {
                        hub.wait_longer(&key, &address);
                    }
                    hub.dialing.lock().expect("unpoisoned").remove(&key);
                });
            }
        }
    }

    fn wait_longer(&self, key: &str, address: &str) {
        let mut redials = self.redials.lock().expect("unpoisoned");
        let place = (key.to_owned(), address.to_owned());
        let previous = redials.get(&place).copied();
        let redial = Redial::after(previous, time::Instant::now(), random_or_zero());
        redials.insert(place, redial);
    }

    async fn dial(self: &Arc<Self>, key: &str, address: &str) -> bool {
        let Some(their) = unhex(key).and_then(|bytes| <[u8; KEY]>::try_from(bytes).ok()) else {
            return false;
        };
        let Ok(Ok(stream)) = time::timeout(DIAL_WAIT, TcpStream::connect(address)).await else {
            return false;
        };
        let line = match wire::dial(
            stream,
            &self.config.identity,
            &their,
            Start::Link,
            &self.hello(),
        )
        .await
        {
            Ok(line) => line,
            Err(Refused::OtherVersion { .. }) => {
                self.mark(key, LinkState::OtherVersion);
                return false;
            }
            Err(Refused::Failed(_)) => return false,
        };
        let dialer = self.config.identity.public;
        Arc::clone(self).take(line, dialer).await;
        true
    }

    fn drop_unapproved(&self, book: &Book) {
        self.lines
            .lock()
            .expect("unpoisoned")
            .retain(|key, _| book.find(key).is_some());
    }

    async fn take(self: Arc<Self>, line: Line, dialed_by: [u8; KEY]) {
        let key = hex(&line.public_key);
        if key == self.own {
            return;
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (outbox, outgoing) = wire::outbox();
        let preferred = self.config.identity.public.min(line.public_key);
        {
            let mut lines = self.lines.lock().expect("unpoisoned");
            if let Some(held) = lines.get(&key)
                && held.dialed_by == preferred
                && dialed_by != preferred
            {
                return;
            }
            lines.insert(
                key.clone(),
                Linked {
                    id,
                    dialed_by,
                    device: line.hello.device.clone(),
                    outbox: outbox.clone(),
                },
            );
        }
        let began = time::Instant::now();
        let book = self
            .edit_book(|book| book.moved(&key, &line.hello))
            .unwrap_or_else(|| self.book());
        if let Some(message) = encoded(&json!({ "kind": BOOK, "book": book })) {
            outbox.put(message);
        }
        drop(outbox);
        self.mark(&key, LinkState::Linked);
        let device = line.hello.device.clone();
        let _ = self.heard.send(Heard {
            public_key: key.clone(),
            device: device.clone(),
            message: json!({ "kind": "linked" }),
        });
        let (heard_tx, mut heard) = mpsc::unbounded_channel::<Value>();
        let carried = tokio::spawn(line.carry(outgoing, heard_tx));
        while let Some(message) = heard.recv().await {
            if message.get("kind").and_then(Value::as_str) == Some(BOOK) {
                self.hear_book(&key, &message);
                continue;
            }
            let _ = self.heard.send(Heard {
                public_key: key.clone(),
                device: device.clone(),
                message,
            });
        }
        let _ = carried.await;
        let still = {
            let mut lines = self.lines.lock().expect("unpoisoned");
            if lines.get(&key).is_some_and(|line| line.id == id) {
                lines.remove(&key);
                false
            } else {
                lines.contains_key(&key)
            }
        };
        if !still {
            self.mark(&key, LinkState::Dropped);
        }
        if began.elapsed() >= STEADY {
            self.redials
                .lock()
                .expect("unpoisoned")
                .retain(|(known, _), _| *known != key);
        } else {
            let address = self
                .kept
                .lock()
                .expect("unpoisoned")
                .find(&key)
                .and_then(|peer| peer.address.clone());
            if let Some(address) = address {
                self.wait_longer(&key, &address);
            }
        }
    }

    fn hear_book(&self, from: &str, message: &Value) {
        let Some(other) = message
            .get(BOOK)
            .and_then(|book| serde_json::from_value::<Book>(book.clone()).ok())
        else {
            return;
        };
        let Some(book) = self.edit_book(|book| book.merge(&other, &self.own, now())) else {
            return;
        };
        self.drop_unapproved(&book);
        self.share_changed(&book, Some(from));
    }

    fn mark(&self, key: &str, state: LinkState) {
        self.seen
            .lock()
            .expect("unpoisoned")
            .peers
            .insert(key.to_owned(), SeenPeer { state, at: now() });
        let _ = self.write_seen();
    }

    fn write_seen(&self) -> Result<(), String> {
        let seen = self.seen.lock().expect("unpoisoned").clone();
        self.config.keep.keep_seen(&seen)
    }
}

fn encoded(message: &Value) -> Option<Arc<[u8]>> {
    wire::encode(message)
        .inspect_err(|error| eprintln!("dotori: not sent to the other PCs: {error}"))
        .ok()
}

fn random_or_zero() -> u64 {
    getrandom::u64().unwrap_or(0)
}

/// Why joining another PC failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinError {
    /// The other PC was not reached or refused the code.
    There(String),
    /// The other PC runs another version of dotori.
    OtherVersion,
    /// This PC could not prepare or keep the join.
    Here(String),
}

impl std::fmt::Display for JoinError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::There(error) | Self::Here(error) => formatter.write_str(error),
            Self::OtherVersion => {
                formatter.write_str("the other PC runs another version of dotori")
            }
        }
    }
}

/// Joins the PC that handed out `code`, reached at one of `addresses`, and approves it in `book`.
/// The inviting PC approves this one in turn. A code carries the addresses of one way only, and
/// the owner may type another. Every address given is dialed at once, and the first in the list
/// that answers is kept, without waiting out the ones that do not.
pub async fn join(
    identity: &Identity,
    hello: &Hello,
    code: &Code,
    addresses: &[String],
    keep: &dyn Keep,
) -> Result<Peer, JoinError> {
    let (stream, address) = first_answer(addresses).await?;
    let line = wire::dial(
        stream,
        identity,
        &code.public_key,
        Start::Join(code.secret),
        hello,
    )
    .await
    .map_err(|refused| match refused {
        Refused::OtherVersion { .. } => JoinError::OtherVersion,
        Refused::Failed(error) if error.contains("broke") => JoinError::There(String::from(
            "the other PC refused the code; make a new one there",
        )),
        Refused::Failed(error) => JoinError::There(error),
    })?;
    let peer = Peer {
        device: line.hello.device.clone(),
        name: line.hello.name.clone(),
        public_key: hex(&line.public_key),
        address: Some(address),
        since: now(),
    };
    keep.edit_book(&mut |book| book.approve(peer.clone()))
        .map_err(JoinError::Here)?;
    Ok(peer)
}

async fn first_answer(addresses: &[String]) -> Result<(TcpStream, String), JoinError> {
    let mut dials = tokio::task::JoinSet::new();
    for (at, address) in addresses.iter().enumerate() {
        let address = address.clone();
        dials.spawn(async move {
            let dialed = match time::timeout(DIAL_WAIT, TcpStream::connect(&address)).await {
                Err(_) => Err(format!("{address} did not answer in time")),
                Ok(Err(error)) => Err(format!("cannot reach {address}: {error}")),
                Ok(Ok(stream)) => Ok(stream),
            };
            (at, address, dialed)
        });
    }
    let mut answers: Vec<Option<Result<(TcpStream, String), String>>> =
        (0..addresses.len()).map(|_| None).collect();
    while let Some(Ok((at, address, dialed))) = dials.join_next().await {
        answers[at] = Some(dialed.map(|stream| (stream, address)));
        let settled = answers.iter().take_while(|answer| answer.is_some()).count();
        if let Some(index) = answers[..settled]
            .iter()
            .position(|answer| matches!(answer, Some(Ok(_))))
            && let Some(Ok(found)) = answers[index].take()
        {
            return Ok(found);
        }
    }
    let failures: Vec<String> = answers
        .into_iter()
        .filter_map(|answer| match answer {
            Some(Err(error)) => Some(error),
            _ => None,
        })
        .collect();
    Err(JoinError::There(if failures.is_empty() {
        String::from("the code names no address")
    } else {
        failures.join("; ")
    }))
}

#[cfg(test)]
#[path = "hub.test.rs"]
mod tests;
