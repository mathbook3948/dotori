//! Keeps this PC linked to every approved PC it can reach. It listens for the others, dials those
//! whose address it knows, keeps one line per PC, and shares the book of approved PCs. A PC with
//! no line of its own to another still reaches it through the PCs between them, which pass the
//! messages on, so the owner's PCs talk as one whenever their lines join them at all. A message
//! passed on names the PC that said it as the PCs between tell it: every approved PC is the
//! owner's, so each takes the others at their word. Messages other than its own reach the caller
//! as `Heard`, from the PC that said them.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_link::Identity;
use dotori_link::KEY;
use dotori_link::hex;
use dotori_link::window::KnownPc;
use dotori_link::window::KnownPcs;
use dotori_link::wire;
use dotori_link::wire::Generation;
use dotori_link::wire::Hello;
use dotori_link::wire::Line;
use dotori_link::wire::Outbox;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use serde_json::value::RawValue;
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;

use crate::peer::Book;
use crate::peer::Invite;
use crate::peer::Peer;
use crate::peer::route::Routes;
#[cfg(test)]
pub(crate) use dialing::BOOK_READ;
use dialing::Doorway;
use dialing::GREETING;
use dialing::GREETING_FROM_ONE;
use dialing::Redial;
use guests::Guests;
pub use joining::JoinError;
pub use joining::join;
pub use keep::Keep;
pub use keep::KeptInMemory;
pub use serving::Visit;

mod dialing;
mod guests;
mod hearing;
mod joining;
mod keep;
mod serving;

const DIAL_WAIT: Duration = Duration::from_secs(5);
const SAME_MOMENT: Duration = DIAL_WAIT.saturating_add(dotori_link::wire::HANDSHAKE_WAIT);
const SAVE_AGAIN: Duration = Duration::from_secs(2);
const BOOK: &str = "book";
const CARRIED: &str = "carried";
const ROUTES: &str = "routes";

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

/// What the port this PC listens on lets in: the lines dotori opens itself, and a browser, which
/// gets the files of the page in the folder `page` and opens its line through it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub lines: bool,
    pub page: Option<PathBuf>,
}

impl Default for Door {
    fn default() -> Self {
        Self {
            lines: true,
            page: None,
        }
    }
}

/// A message from another PC.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub public_key: String,
    pub device: String,
    /// The number of the line it came on. Later lines have higher numbers.
    pub line: u64,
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
    /// The PC whose line it is reached through while it is linked through another, if it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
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
    since: time::Instant,
    device: String,
    outbox: Outbox,
}

impl Drop for Linked {
    fn drop(&mut self) {
        self.outbox.hang_up();
    }
}

#[derive(Clone, Debug)]
enum News {
    Book {
        other: Book,
        own: String,
        from: String,
        at: u64,
    },
    Moved {
        public_key: String,
        hello: Hello,
    },
}

impl News {
    fn tell(&self, book: &mut Book) -> bool {
        match self {
            Self::Book {
                other,
                own,
                from,
                at,
            } => book.merge(other, own, from, *at),
            Self::Moved { public_key, hello } => book.moved(public_key, hello),
        }
    }
}

#[derive(Debug, Default)]
struct Known {
    book: Book,
    unsaved: VecDeque<News>,
}

impl Known {
    fn stored(&mut self, book: Book) {
        self.book = book;
        for news in &self.unsaved {
            news.tell(&mut self.book);
        }
    }
}

/// The lines to the other PCs. What it knows of them is answered from memory, and a separate
/// task keeps it on disk, so a slow disk never holds up what the PCs say to each other.
#[derive(Debug)]
pub struct Hub {
    runs_on: Handle,
    config: HubConfig,
    own: String,
    lines: Mutex<HashMap<String, Linked>>,
    dialing: Mutex<HashSet<String>>,
    redials: Mutex<HashMap<(String, String), Redial>>,
    seen: Mutex<Seen>,
    saved: Mutex<Seen>,
    heard: mpsc::UnboundedSender<Heard>,
    next: AtomicU64,
    ended_before: AtomicU64,
    listening: Mutex<Option<(SocketAddr, tokio::task::AbortHandle)>>,
    door: watch::Sender<Door>,
    greeting: Doorway,
    browsing: Guests,
    asking: Doorway,
    owns: OnceLock<fn(Visit) -> bool>,
    own_invite: Mutex<Option<Invite>>,
    address: Mutex<Option<String>>,
    generation: Mutex<Generation>,
    behind: watch::Sender<Option<Generation>>,
    known: Mutex<Known>,
    storing: Mutex<()>,
    unsaved: Notify,
    shared: Mutex<Option<Book>>,
    joining: AtomicBool,
    routes: Mutex<Routes>,
    reached: Mutex<BTreeMap<String, Way>>,
    arrivals: watch::Sender<()>,
    reach: watch::Sender<()>,
    said: AtomicU64,
    carrying: AtomicU64,
    windows: mpsc::UnboundedSender<Window>,
    unserved: Mutex<Option<mpsc::UnboundedReceiver<Window>>>,
    cuts: Mutex<Vec<(String, watch::Sender<bool>)>>,
    pcs: watch::Sender<KnownPcs>,
}

/// A line an approved window, such as a phone, opened to this PC. `cut` turns true once the owner
/// takes the window away, or the same window opens a newer line, so whoever serves the line ends
/// it. `pcs` holds the PCs the window may open a line to, as this PC knows them now.
#[derive(Debug)]
pub struct Window {
    pub line: Line,
    pub cut: watch::Receiver<bool>,
    pub pcs: watch::Receiver<KnownPcs>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Way {
    by: String,
    number: u64,
}

impl Hub {
    /// Starts listening, if `listen` is set, and dialing the approved PCs.
    pub async fn start(
        config: HubConfig,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Heard>), String> {
        let listener = match config.listen {
            Some(address) => Some(Self::bind(address).await?),
            None => None,
        };
        Self::start_with_listener(config, Door::default(), listener)
    }

    /// Starts dialing the approved PCs and, when `listener` is given, accepts connections on
    /// that bound socket instead of binding `config.listen`. `door` is what that port lets in.
    pub fn start_with_listener(
        config: HubConfig,
        door: Door,
        listener: Option<TcpListener>,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Heard>), String> {
        let mut seen = config.keep.seen();
        for peer in seen.peers.values_mut() {
            if peer.state == LinkState::Linked {
                peer.state = LinkState::Dropped;
            }
        }
        let (heard, hearing) = mpsc::unbounded_channel();
        let (windows, unserved) = mpsc::unbounded_channel();
        let hub = Arc::new(Self {
            runs_on: Handle::current(),
            own: hex(&config.identity.public),
            address: Mutex::new(config.address.clone()),
            config,
            lines: Mutex::new(HashMap::new()),
            dialing: Mutex::new(HashSet::new()),
            redials: Mutex::new(HashMap::new()),
            seen: Mutex::new(seen),
            saved: Mutex::default(),
            heard,
            next: AtomicU64::new(1),
            ended_before: AtomicU64::new(0),
            listening: Mutex::new(None),
            door: watch::Sender::new(door),
            greeting: Doorway::new(GREETING, GREETING_FROM_ONE),
            browsing: Guests::new(serving::BROWSING, serving::BROWSING_FROM_ONE),
            asking: Doorway::new(serving::ASKING, serving::ASKING_FROM_ONE),
            owns: OnceLock::new(),
            own_invite: Mutex::new(None),
            generation: Mutex::default(),
            behind: watch::Sender::default(),
            known: Mutex::default(),
            storing: Mutex::new(()),
            unsaved: Notify::new(),
            shared: Mutex::new(None),
            joining: AtomicBool::new(false),
            routes: Mutex::new(Routes::default()),
            reached: Mutex::new(BTreeMap::new()),
            arrivals: watch::Sender::default(),
            reach: watch::Sender::default(),
            said: AtomicU64::new(now_ms().cast_unsigned()),
            carrying: AtomicU64::new(now_ms().cast_unsigned() << 20),
            windows,
            unserved: Mutex::new(Some(unserved)),
            cuts: Mutex::new(Vec::new()),
            pcs: watch::Sender::default(),
        });
        hub.pcs_changed(&hub.book());
        let _ = hub.config.keep.keep_seen(&hub.seen_now());
        tokio::spawn(Arc::clone(&hub).save());
        if let Some(listener) = listener {
            hub.listen_on(listener)?;
        }
        tokio::spawn(Arc::clone(&hub).dial_all());
        Ok((hub, hearing))
    }

    /// The lines that approved windows, such as phones, open to this PC, for the app channel to
    /// serve. Only the first call gets them; until then such lines are hung up.
    pub fn windows(&self) -> Option<mpsc::UnboundedReceiver<Window>> {
        self.unserved.lock().expect("unpoisoned").take()
    }

    fn open_window(self: &Arc<Self>, line: Line) {
        if self.unserved.lock().expect("unpoisoned").is_some() {
            return;
        }
        let key = hex(&line.public_key);
        let (cutting, cut) = watch::channel(false);
        let mut cuts = self.cuts.lock().expect("unpoisoned");
        if !self.book().find(&key).is_some_and(|peer| peer.window) {
            return;
        }
        cuts.retain(|(other, cutting)| {
            if *other == key {
                cutting.send_replace(true);
            }
            !cutting.is_closed()
        });
        cuts.push((key.clone(), cutting.clone()));
        drop(cuts);
        let pcs = self.pcs.subscribe();
        if self.windows.send(Window { line, cut, pcs }).is_err() {
            return;
        }
        self.mark(&key, LinkState::Linked, None);
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            cutting.closed().await;
            let open = hub
                .cuts
                .lock()
                .expect("unpoisoned")
                .iter()
                .any(|(other, cutting)| *other == key && !cutting.is_closed());
            if !open {
                hub.mark(&key, LinkState::Dropped, None);
            }
        });
    }

    /// Queues `message` for the PC with `key` without waiting, and says whether it was queued. It
    /// goes on the line that leads to that PC. A line too far behind to take it is ended, so its
    /// PC links again and gets whole copies.
    pub fn send(&self, key: &str, message: Value) -> bool {
        let Some(by) = self.way_to(key) else {
            return false;
        };
        let Some(message) = raw(&message).and_then(|message| self.carried(key, &message, None))
        else {
            return false;
        };
        self.put(&by, message)
    }

    /// Queues `message` for the PC with `key` only while the line that leads to it has `room`
    /// bytes for it, and says whether it was queued. A message left out never ends the line.
    pub fn offer(&self, key: &str, message: &Value, room: usize) -> bool {
        let Some(by) = self.way_to(key) else {
            return false;
        };
        let Some(message) =
            raw(message).and_then(|message| self.carried(key, &message, Some(room)))
        else {
            return false;
        };
        self.offer_on(&by, message, room)
    }

    /// Changes each time a PC comes into reach.
    pub fn arrivals(&self) -> watch::Receiver<()> {
        self.arrivals.subscribe()
    }

    /// Changes each time a PC comes into reach or goes out of it.
    pub fn reach(&self) -> watch::Receiver<()> {
        self.reach.subscribe()
    }

    /// Whether this PC's own line leads to the PC with `key`, with no PC between to pass its
    /// messages on.
    pub fn reached_directly(&self, key: &str) -> bool {
        self.way_to(key).is_some_and(|by| by == key)
    }

    fn offer_on(&self, by: &str, message: Arc<[u8]>, room: usize) -> bool {
        self.lines
            .lock()
            .expect("unpoisoned")
            .get(by)
            .is_some_and(|line| line.outbox.offer(message, room))
    }

    /// Queues `message` for every approved PC reached, linked or through others, without
    /// waiting. Each copy names the PC it is for, so a PC between that has not yet heard that a PC
    /// was taken away passes nothing on to it. A line too far behind to take it is ended, as with
    /// `send`.
    pub fn broadcast(&self, message: &Value) {
        let Some(message) = raw(message) else {
            return;
        };
        let ways: Vec<(String, String)> = self
            .reached
            .lock()
            .expect("unpoisoned")
            .iter()
            .map(|(key, way)| (key.clone(), way.by.clone()))
            .collect();
        for (key, by) in ways {
            if let Some(message) = self.carried(&key, &message, None) {
                self.put(&by, message);
            }
        }
    }

    fn way_to(&self, key: &str) -> Option<String> {
        self.reached
            .lock()
            .expect("unpoisoned")
            .get(key)
            .map(|way| way.by.clone())
    }

    fn carried(&self, to: &str, message: &RawValue, room: Option<usize>) -> Option<Arc<[u8]>> {
        encoded(&Carried {
            kind: CARRIED,
            from: &self.own,
            to,
            id: self.carrying.fetch_add(1, Ordering::Relaxed),
            room,
            message,
        })
    }

    fn put(&self, by: &str, message: Arc<[u8]>) -> bool {
        let mut lines = self.lines.lock().expect("unpoisoned");
        let Some(line) = lines.get(by) else {
            return false;
        };
        if line.outbox.put(message) {
            return true;
        }
        lines.remove(by);
        drop(lines);
        self.lines_changed();
        false
    }

    /// What the owner calls the PC with `key`, this one included.
    pub fn name_of(&self, key: &str) -> String {
        if key == self.own {
            return self.config.name.clone();
        }
        self.known()
            .find(key)
            .map(called)
            .unwrap_or_else(|| format!("PC {}", key.get(..6).unwrap_or(key)))
    }

    /// What the owner calls the PC whose records name it `device`, if they approved it.
    pub fn name_of_device(&self, device: &str) -> Option<String> {
        self.key_of_device(device).map(|key| self.name_of(&key))
    }

    /// The key of the approved PC that calls its device `device`.
    pub fn key_of_device(&self, device: &str) -> Option<String> {
        self.approved()
            .into_iter()
            .find(|key| self.device_of(key) == device)
    }

    /// This PC's key, as the others know it.
    pub fn own(&self) -> &str {
        &self.own
    }

    /// The keys of every PC the owner approved, linked now or not. Windows on other devices are
    /// left out, as they never link with the PCs.
    pub fn approved(&self) -> Vec<String> {
        self.known()
            .peers
            .into_iter()
            .filter(|peer| !peer.window)
            .map(|peer| peer.public_key)
            .filter(|key| *key != self.own)
            .collect()
    }

    /// The keys of every PC the owner took away.
    pub fn removed(&self) -> Vec<String> {
        self.known().removed.into_iter().collect()
    }

    /// Lets a page join from the address alone when `owns` can tell that the owner opened it.
    /// `owns` may take its time. Only the first call counts, and without one every page needs an
    /// invite.
    pub fn know_owner_by(&self, owns: fn(Visit) -> bool) {
        let _ = self.owns.set(owns);
    }

    /// Changes what the port lets in from now on. Closing it to browsers also ends the lines they
    /// have open.
    pub fn set_door(&self, door: Door) {
        self.door.send_if_modified(|now| {
            let changed = *now != door;
            *now = door;
            changed
        });
    }

    /// Where this PC listens for the others, if it does.
    pub fn listening(&self) -> Option<SocketAddr> {
        self.listening
            .lock()
            .expect("unpoisoned")
            .as_ref()
            .map(|(address, _)| *address)
    }

    /// The keys and devices of the PCs reached now, linked or through others.
    pub fn linked(&self) -> Vec<(String, String)> {
        let reached: Vec<String> = self
            .reached
            .lock()
            .expect("unpoisoned")
            .keys()
            .cloned()
            .collect();
        reached
            .into_iter()
            .map(|key| {
                let device = self.device_of(&key);
                (key, device)
            })
            .collect()
    }

    fn device_of(&self, key: &str) -> String {
        if let Some(line) = self.lines.lock().expect("unpoisoned").get(key) {
            return line.device.clone();
        }
        self.known
            .lock()
            .expect("unpoisoned")
            .book
            .find(key)
            .map(|peer| peer.device.clone())
            .unwrap_or_default()
    }

    /// Ends every line now, so each PC links again. A line from before a sleep can look alive
    /// here long after the other PC gave up on it.
    pub fn hang_up_all(&self) {
        let lines = self.lines.lock().expect("unpoisoned");
        self.ended_before
            .store(self.next.load(Ordering::SeqCst), Ordering::SeqCst);
        for line in lines.values() {
            line.outbox.hang_up();
        }
    }

    /// Whether `heard` came on a line that `hang_up_all` ended. Nothing tells how long ago such a
    /// message was sent, so it says nothing of how its PC stands now. It holds for what another PC
    /// sent, by the line that brought it, and not for the hub's own `linked`.
    pub fn from_ended_line(&self, heard: &Heard) -> bool {
        heard.line < self.ended_before.load(Ordering::SeqCst)
    }

    /// The number of the way that leads to the PC with `key` while it is reached. A PC that
    /// links again, or is reached again after it was lost or by another line, gets a new number,
    /// so a caller can tell a link that dropped and came back from one that held.
    pub fn line_of(&self, key: &str) -> Option<u64> {
        self.reached
            .lock()
            .expect("unpoisoned")
            .get(key)
            .map(|way| way.number)
    }

    fn hello(&self) -> Hello {
        Hello {
            device: self.config.device.clone(),
            name: self.config.name.clone(),
            address: self.address.lock().expect("unpoisoned").clone(),
            window: false,
            generation: Some(self.generation()),
        }
    }

    fn generation(&self) -> Generation {
        self.generation.lock().expect("unpoisoned").clone()
    }

    fn read_generation(&self) {
        match self.config.keep.generation() {
            Ok(generation) => *self.generation.lock().expect("unpoisoned") = generation,
            Err(error) => eprintln!("dotori: {error}"),
        }
    }

    /// Waits until a PC that holds data of a later generation than this PC's answers, and gives
    /// that generation. This PC's data is then of the past, and no line to that PC opens.
    pub async fn behind(&self) -> Generation {
        let mut behind = self.behind.subscribe();
        loop {
            if let Some(generation) = behind.borrow_and_update().clone() {
                return generation;
            }
            if behind.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    fn shares_data_with(&self, key: &str, hello: &Hello) -> bool {
        let ours = self.generation();
        let Some(theirs) = &hello.generation else {
            if ours == Generation::default() {
                return true;
            }
            self.mark(key, LinkState::OtherVersion, None);
            return false;
        };
        if *theirs > ours {
            self.behind.send_if_modified(|behind| {
                let later = behind.as_ref().is_none_or(|known| theirs > known);
                if later {
                    *behind = Some(theirs.clone());
                }
                later
            });
        }
        *theirs == ours
    }

    /// The address this PC gives the others to reach it at now.
    pub fn address(&self) -> Option<String> {
        self.address.lock().expect("unpoisoned").clone()
    }

    /// Changes the address this PC gives the others to reach it at, from the next PC it links
    /// with, as when the owner lets the others reach it or stops them.
    pub fn set_address(&self, address: Option<String>) {
        *self.address.lock().expect("unpoisoned") = address;
        self.pcs_changed(&self.known());
    }

    fn pcs_changed(&self, book: &Book) {
        let own = KnownPc {
            public_key: self.own.clone(),
            name: self.config.name.clone(),
            address: self.address(),
        };
        let others = book
            .peers
            .iter()
            .filter(|peer| !peer.window && peer.public_key != self.own)
            .map(|peer| KnownPc {
                public_key: peer.public_key.clone(),
                name: called(peer),
                address: peer.address.clone(),
            });
        let now = KnownPcs {
            pcs: std::iter::once(own).chain(others).collect(),
            gone: book.removed.iter().cloned().collect(),
        };
        self.pcs.send_if_modified(|pcs| {
            let changed = *pcs != now;
            *pcs = now;
            changed
        });
    }

    fn known(&self) -> Book {
        self.known.lock().expect("unpoisoned").book.clone()
    }

    fn book(&self) -> Book {
        let _storing = self.storing.lock().expect("unpoisoned");
        let read = self.config.keep.book();
        self.read_generation();
        let mut known = self.known.lock().expect("unpoisoned");
        match read {
            Ok(book) => known.stored(book),
            Err(error) => eprintln!("dotori: {error}"),
        }
        known.book.clone()
    }

    fn approve(&self, peer: Peer) -> Option<Book> {
        let _storing = self.storing.lock().expect("unpoisoned");
        let mut last = None;
        let edited = self.config.keep.edit_book(&mut |book| {
            let changed = book.approve(peer.clone());
            last = Some(book.clone());
            changed
        });
        let mut known = self.known.lock().expect("unpoisoned");
        if let Some(last) = last {
            known.stored(last);
        }
        match edited {
            Ok(edited) => edited.map(|_| known.book.clone()),
            Err(error) => {
                eprintln!("dotori: the book of PCs is left alone: {error}");
                None
            }
        }
    }

    fn learn(&self, news: News) -> Option<Book> {
        let book = {
            let mut known = self.known.lock().expect("unpoisoned");
            if !news.tell(&mut known.book) {
                return None;
            }
            known.unsaved.push_back(news);
            known.book.clone()
        };
        self.unsaved.notify_one();
        Some(book)
    }

    async fn save(self: Arc<Self>) {
        loop {
            self.unsaved.notified().await;
            while !self.keep_learned().await {
                time::sleep(SAVE_AGAIN).await;
            }
        }
    }

    /// Keeps on disk what this PC learned of the others and had not kept yet, as before dotori
    /// quits. Says whether all of the book is kept.
    pub async fn keep_learned(self: &Arc<Self>) -> bool {
        let hub = Arc::clone(self);
        self.runs_on
            .spawn_blocking(move || hub.save_now())
            .await
            .unwrap_or(false)
    }

    fn save_now(&self) -> bool {
        let kept = self.save_news();
        let seen = self.seen_now();
        if *self.saved.lock().expect("unpoisoned") != seen
            && self.config.keep.keep_seen(&seen).is_ok()
        {
            *self.saved.lock().expect("unpoisoned") = seen;
        }
        kept
    }

    fn save_news(&self) -> bool {
        let _storing = self.storing.lock().expect("unpoisoned");
        let news = self.known.lock().expect("unpoisoned").unsaved.clone();
        if news.is_empty() {
            return true;
        }
        let mut last = None;
        let edited = self.config.keep.edit_book(&mut |book| {
            let changed = news
                .iter()
                .fold(false, |changed, news| news.tell(book) | changed);
            last = Some(book.clone());
            changed
        });
        if let Err(error) = edited {
            eprintln!("dotori: what the other PCs told is not kept yet: {error}");
            return false;
        }
        let mut known = self.known.lock().expect("unpoisoned");
        known.unsaved.drain(..news.len());
        if let Some(last) = last {
            known.stored(last);
        }
        true
    }

    fn share_changed(&self, book: &Book, except: Option<&str>) {
        self.pcs_changed(book);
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

    fn drop_unapproved(&self, book: &Book) {
        let dropped = {
            let mut lines = self.lines.lock().expect("unpoisoned");
            let before = lines.len();
            lines.retain(|key, _| book.find(key).is_some());
            lines.len() < before
        };
        if dropped {
            self.lines_changed();
        } else {
            self.rerouted();
        }
        self.cuts
            .lock()
            .expect("unpoisoned")
            .retain(|(key, cutting)| {
                if book.find(key).is_some() {
                    return !cutting.is_closed();
                }
                cutting.send_replace(true);
                false
            });
    }
}

fn called(peer: &Peer) -> String {
    if peer.name.trim().is_empty() {
        format!("PC {}", peer.device.get(..6).unwrap_or(&peer.device))
    } else {
        peer.name.clone()
    }
}

#[derive(Serialize)]
struct Carried<'a> {
    kind: &'static str,
    from: &'a str,
    to: &'a str,
    id: u64,
    room: Option<usize>,
    message: &'a RawValue,
}

fn raw(message: &Value) -> Option<Box<RawValue>> {
    serde_json::value::to_raw_value(message)
        .inspect_err(|error| eprintln!("dotori: not sent to the other PCs: {error}"))
        .ok()
}

fn encoded(message: &impl Serialize) -> Option<Arc<[u8]>> {
    wire::encode(message)
        .inspect_err(|error| eprintln!("dotori: not sent to the other PCs: {error}"))
        .ok()
}

#[cfg(test)]
#[path = "hub.test.rs"]
mod tests;
