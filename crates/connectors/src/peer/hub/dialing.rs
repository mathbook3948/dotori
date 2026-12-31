//! The lines themselves: listening for the other PCs, dialing those whose address is known,
//! waiting longer after each failed dial, and taking each new line until it ends.
//!
//! Two PCs that dial each other at the same moment keep the line the PC with the smaller key
//! dialed. A PC has one address and dials it only while it holds no line, so a dial that began
//! before a line was taken arrives within the time a dial and its handshake may take. One that
//! arrives later means the other PC lost that line, as when its network changed, and the new line
//! takes its place.

use std::collections::HashMap;
use std::net::IpAddr;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_link::KEY;
use dotori_link::hex;
use dotori_link::unhex;
use dotori_link::wire;
use dotori_link::wire::Admit;
use dotori_link::wire::Ends;
use dotori_link::wire::Line;
use dotori_link::wire::Refused;
use dotori_link::wire::Start;
use serde_json::Value;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::OwnedSemaphorePermit;
use tokio::sync::Semaphore;
use tokio::sync::mpsc;
use tokio::time;

use crate::peer::Peer;
use crate::peer::now;

use super::BOOK;
use super::CARRIED;
use super::DIAL_WAIT;
use super::Heard;
use super::Hub;
use super::LinkState;
use super::Linked;
use super::News;
use super::ROUTES;
use super::SAME_MOMENT;
use super::encoded;
use super::hearing::routes;

const DIAL_TICK: Duration = Duration::from_millis(500);
const REDIAL_FIRST: Duration = Duration::from_secs(2);
const REDIAL_LONGEST: Duration = Duration::from_secs(60);
const STEADY: Duration = Duration::from_secs(60);
const BOOK_EVERY: u32 = 10;
/// How long a change another process made to the book, as a window does, may go unseen.
#[cfg(test)]
pub(crate) const BOOK_READ: Duration = DIAL_TICK.saturating_mul(BOOK_EVERY);
pub(super) const GREETING: usize = 16;
pub(super) const GREETING_FROM_ONE: usize = 4;
const ARRIVING: usize = 64;
const ARRIVING_FROM_ONE: usize = 16;
const FIRST_BYTE_WAIT: Duration = Duration::from_secs(3);

/// What opened a line: dotori itself, a page in a browser, or a page that asks to join with the
/// invite this PC gives only a page the owner opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Caller {
    App,
    Page,
    OwnPage,
}

/// How many may be let in at once, in all and from one address.
#[derive(Debug)]
pub(super) struct Doorway {
    places: Arc<Semaphore>,
    from_one: usize,
    inside: Arc<Mutex<HashMap<IpAddr, usize>>>,
}

/// A place inside a [`Doorway`], given back when dropped.
#[derive(Debug)]
pub(super) struct Turn {
    _place: OwnedSemaphorePermit,
    inside: Arc<Mutex<HashMap<IpAddr, usize>>>,
    from: IpAddr,
}

impl Doorway {
    pub(super) fn new(places: usize, from_one: usize) -> Self {
        Self {
            places: Arc::new(Semaphore::new(places)),
            from_one,
            inside: Arc::default(),
        }
    }

    pub(super) fn enter(&self, from: IpAddr) -> Option<Turn> {
        let mut inside = self.inside.lock().expect("unpoisoned");
        let count = inside.get(&from).copied().unwrap_or_default();
        if count >= self.from_one {
            return None;
        }
        let place = Arc::clone(&self.places).try_acquire_owned().ok()?;
        inside.insert(from, count + 1);
        Some(Turn {
            _place: place,
            inside: Arc::clone(&self.inside),
            from,
        })
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut inside = self.inside.lock().expect("unpoisoned");
        if let Some(count) = inside.get_mut(&self.from) {
            *count -= 1;
            if *count == 0 {
                inside.remove(&self.from);
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Redial {
    wait: Duration,
    pub(super) at: time::Instant,
}

impl Redial {
    pub(super) fn after(previous: Option<Self>, now: time::Instant, random: u64) -> Self {
        let wait = previous.map_or(REDIAL_FIRST, |previous| {
            previous.wait.saturating_mul(2).min(REDIAL_LONGEST)
        });
        Self {
            wait,
            at: now + spread(wait, random),
        }
    }
}

pub(super) fn spread(wait: Duration, random: u64) -> Duration {
    let half = wait / 2;
    let room = u64::try_from(half.as_nanos()).unwrap_or(u64::MAX);
    half + Duration::from_nanos(random % room.saturating_add(1))
}

fn random_or_zero() -> u64 {
    getrandom::u64().unwrap_or(0)
}

impl Hub {
    /// Binds a TCP listener at `address` so callers can claim the port before loading secrets.
    pub async fn bind(address: SocketAddr) -> Result<TcpListener, String> {
        TcpListener::bind(address)
            .await
            .map_err(|error| format!("cannot listen on {address}: {error}"))
    }

    /// Starts listening at `address` unless this PC listens already, as when the owner lets the
    /// others reach it while dotori runs, and says where it listens.
    pub async fn listen_at(self: &Arc<Self>, address: SocketAddr) -> Result<SocketAddr, String> {
        if let Some(listening) = self.listening() {
            return Ok(listening);
        }
        let listener = self
            .runs_on
            .spawn(Self::bind(address))
            .await
            .map_err(|error| error.to_string())??;
        self.listen_on(listener)
    }

    pub(super) fn listen_on(self: &Arc<Self>, listener: TcpListener) -> Result<SocketAddr, String> {
        let bound = listener.local_addr().map_err(|error| error.to_string())?;
        let mut listening = self.listening.lock().expect("unpoisoned");
        if let Some((address, _)) = listening.as_ref() {
            return Ok(*address);
        }
        let accepting = self.runs_on.spawn(Arc::clone(self).listen(listener));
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

    async fn listen(self: Arc<Self>, listener: TcpListener) {
        let arriving = Doorway::new(ARRIVING, ARRIVING_FROM_ONE);
        loop {
            let Ok((stream, from)) = listener.accept().await else {
                time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let door = self.door.borrow().clone();
            let visitor = SocketAddr::new(from.ip().to_canonical(), from.port());
            let from = visitor.ip();
            if door.page.is_none() {
                if door.lines {
                    self.greet_a_line(stream, from);
                }
                continue;
            }
            let Some(turn) = arriving.enter(from) else {
                continue;
            };
            let hub = Arc::clone(&self);
            tokio::spawn(async move {
                let mut first = [0u8];
                let peeked = time::timeout(FIRST_BYTE_WAIT, stream.peek(&mut first)).await;
                drop(turn);
                match peeked {
                    Ok(Ok(1)) if wire::opens_a_line(first[0]) => {
                        if door.lines {
                            hub.greet_a_line(stream, from);
                        }
                    }
                    Ok(Ok(1)) => hub.serve_page(stream, visitor).await,
                    _ => {}
                }
            });
        }
    }

    fn greet_a_line(self: &Arc<Self>, stream: TcpStream, from: IpAddr) {
        if let Some(turn) = self.greeting.enter(from) {
            tokio::spawn(Arc::clone(self).greet(stream.into(), Caller::App, turn));
        }
    }

    pub(super) async fn greet(self: Arc<Self>, ends: Ends, from: Caller, turn: Turn) {
        let reading = Arc::clone(&self);
        let book = tokio::task::spawn_blocking(move || reading.book())
            .await
            .unwrap_or_else(|_| self.known());
        let took = AtomicBool::new(false);
        let admit = |key: &[u8; KEY], start: &Start| match start {
            Start::Link if book.find(&hex(key)).is_some() => Admit::Yes,
            Start::Link if book.removed.contains(&hex(key)) => Admit::Removed,
            Start::Link => Admit::No,
            Start::Join(_) => {
                if book.removed.contains(&hex(key)) || self.joining.swap(true, Ordering::SeqCst) {
                    return Admit::No;
                }
                took.store(true, Ordering::SeqCst);
                Admit::Yes
            }
        };
        let answered = wire::answer(
            ends,
            &self.config.identity,
            admit,
            || {
                let invite = match from {
                    Caller::App | Caller::Page => self.config.keep.invite(),
                    Caller::OwnPage => self.own_invite.lock().expect("unpoisoned").clone(),
                };
                invite.and_then(|invite| invite.open(now()))
            },
            &self.hello(),
        )
        .await;
        let place = turn.from;
        drop(turn);
        let answered = answered.and_then(|(line, start)| match from {
            Caller::Page | Caller::OwnPage if !line.hello.window => {
                Err(Refused::from("a page opens a line only as a window"))
            }
            Caller::App | Caller::Page | Caller::OwnPage => Ok((line, start)),
        });
        if let Ok((line, Start::Join(_))) = &answered {
            Arc::clone(&self).welcome(line, from).await;
        }
        if took.load(Ordering::SeqCst) {
            self.joining.store(false, Ordering::SeqCst);
        }
        match answered {
            Ok((_, Start::Join(_))) => {}
            Ok((line, Start::Link))
                if book
                    .find(&hex(&line.public_key))
                    .is_some_and(|peer| peer.window != line.hello.window) => {}
            Ok((line, Start::Link)) if line.hello.window => self.open_window(line),
            Ok((line, Start::Link)) => {
                let dialer = line.public_key;
                self.called_from.lock().expect("unpoisoned").insert(place);
                self.take(line, dialer).await;
            }
            Err(Refused::OtherVersion { public_key, .. }) => {
                let key = hex(&public_key);
                if book.find(&key).is_some() {
                    self.mark(&key, LinkState::OtherVersion, None);
                }
            }
            Err(Refused::Removed | Refused::Failed(_)) => {}
        }
    }

    /// Whether another of the owner's PCs is at `address`.
    pub(super) fn is_known_pc(&self, address: IpAddr) -> bool {
        let at = |peer: &Peer| {
            peer.address
                .as_deref()
                .and_then(|known| known.parse::<SocketAddr>().ok())
                .is_some_and(|known| known.ip().to_canonical() == address)
        };
        let called = self.called_from.lock().expect("unpoisoned");
        called.contains(&address)
            || self
                .book()
                .peers
                .iter()
                .any(|peer| !peer.window && at(peer))
    }

    async fn welcome(self: Arc<Self>, line: &Line, from: Caller) {
        let peer = Peer {
            device: line.hello.device.clone(),
            name: line.hello.name.clone(),
            public_key: hex(&line.public_key),
            address: line.hello.address.clone(),
            since: now(),
            heard: now(),
            window: line.hello.window,
        };
        let hub = Arc::clone(&self);
        let approved = tokio::task::spawn_blocking(move || {
            if from != Caller::OwnPage {
                hub.config.keep.spend_invite();
            }
            hub.approve(peer)
        })
        .await;
        if let Ok(Some(book)) = approved {
            self.share_changed(&book, None);
        }
    }

    pub(super) async fn dial_all(self: Arc<Self>) {
        let mut every = time::interval(DIAL_TICK);
        let mut ticks = 0_u32;
        loop {
            every.tick().await;
            ticks = ticks.wrapping_add(1);
            let book = if ticks % BOOK_EVERY == 1 {
                let reading = Arc::clone(&self);
                let book = tokio::task::spawn_blocking(move || reading.book())
                    .await
                    .unwrap_or_else(|_| self.known());
                self.drop_unapproved(&book);
                self.share_changed(&book, None);
                book
            } else {
                self.known()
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
                let Some(address) = peer.address.clone().filter(|_| !peer.window) else {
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
                self.mark(key, LinkState::OtherVersion, None);
                return false;
            }
            Err(Refused::Removed | Refused::Failed(_)) => return false,
        };
        let dialer = self.config.identity.public;
        Arc::clone(self).take(line, dialer).await;
        true
    }

    pub(super) async fn take(self: Arc<Self>, line: Line, dialed_by: [u8; KEY]) {
        let key = hex(&line.public_key);
        if key == self.own {
            return;
        }
        let (outbox, outgoing) = wire::outbox();
        let preferred = self.config.identity.public.min(line.public_key);
        let id = {
            let mut lines = self.lines.lock().expect("unpoisoned");
            if let Some(held) = lines.get(&key)
                && held.dialed_by == preferred
                && dialed_by != preferred
                && held.since.elapsed() < SAME_MOMENT
            {
                return;
            }
            let id = self.next.fetch_add(1, Ordering::SeqCst);
            lines.insert(
                key.clone(),
                Linked {
                    id,
                    dialed_by,
                    since: time::Instant::now(),
                    device: line.hello.device.clone(),
                    outbox: outbox.clone(),
                },
            );
            id
        };
        let began = time::Instant::now();
        let book = self
            .learn(News::Moved {
                public_key: key.clone(),
                hello: line.hello.clone(),
            })
            .unwrap_or_else(|| self.known());
        if let Some(message) = encoded(&json!({ "kind": BOOK, "book": book })) {
            outbox.put(message);
        }
        if let Some(message) = routes(&self.routes.lock().expect("unpoisoned").all()) {
            outbox.put(message);
        }
        drop(outbox);
        self.lines_changed();
        let _ = self.heard.send(Heard {
            public_key: key.clone(),
            device: line.hello.device.clone(),
            line: id,
            message: json!({ "kind": "linked" }),
        });
        let (heard_tx, mut heard) = mpsc::unbounded_channel::<Value>();
        let carried = tokio::spawn(line.carry(outgoing, heard_tx));
        while let Some(message) = heard.recv().await {
            match message.get("kind").and_then(Value::as_str) {
                Some(BOOK) => self.hear_book(&key, &message),
                Some(ROUTES) => self.hear_routes(&key, &message),
                Some(CARRIED) => self.hear_carried(&key, id, message),
                _ => {}
            }
        }
        let _ = carried.await;
        {
            let mut lines = self.lines.lock().expect("unpoisoned");
            if lines.get(&key).is_some_and(|line| line.id == id) {
                lines.remove(&key);
            }
        }
        self.lines_changed();
        if began.elapsed() >= STEADY {
            self.redials
                .lock()
                .expect("unpoisoned")
                .retain(|(known, _), _| *known != key);
        } else {
            let address = self
                .known()
                .find(&key)
                .and_then(|peer| peer.address.clone());
            if let Some(address) = address {
                self.wait_longer(&key, &address);
            }
        }
    }
}
