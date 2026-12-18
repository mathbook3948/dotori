use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use dotori_core::BoxFuture;
use dotori_core::channel::AppWindow;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::channel::Traffic;
use dotori_core::clock::now_ms;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Failure;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Place;
use dotori_core::tool::Origin;
use dotori_link::form::Closed;
use dotori_link::form::Form;
use dotori_link::quote::QuoteForm;
use dotori_link::room::RoomName;
use dotori_link::window::STILL;
use dotori_link::window::Spot;
use dotori_link::window::ToWindow;
use dotori_link::window::build;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time;

use crate::peer::hub::Window;
use serving::Gate;
use serving::serve;
use serving::serve_window;

mod serving;

/// The channel id of the app. Everyone who reaches it is the owner.
pub const APP: &str = "app";
/// The only place in the app. Every window shows the same conversation.
pub const MAIN: &str = "main";
const OWNER: &str = "owner";
const BACKLOG: usize = 500;
const LIVE: usize = 1024;
const WINDOWS: usize = 32;
const REVEAL_FOR: Duration = Duration::from_secs(30);
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);

/// What the owner splits apart on the memory page, by its number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Split {
    /// A fact out of the fact that absorbed it.
    Fact(String),
    /// Another name out of the entity it was joined to.
    Alias(String),
    /// A person, place or thing, by its id, out of the group named so.
    Group { entity: String, group: String },
    /// Another name of a group out of the group it was joined to.
    GroupName(String),
}

/// The app channel on the daemon's side. Windows connect over local TCP and prove themselves
/// with a token the daemon writes where only the user can read it.
#[derive(Debug)]
pub struct AppChannel {
    id: ChannelId,
    run: String,
    token: Secret<String>,
    build: String,
    still: Duration,
    reveal_for: Duration,
    listener: Mutex<Option<std::net::TcpListener>>,
    windows: Mutex<Option<mpsc::UnboundedReceiver<Window>>>,
    hub: Arc<Hub>,
}

/// What the owner decided about the call `id`: allowed (`ok`) or declined, and with `app_wide`,
/// allowed along with every later act on the same app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub id: u64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub app_wide: bool,
}

#[derive(Debug)]
struct Hub {
    shown: Mutex<Shown>,
    live: broadcast::Sender<Published>,
    next_id: AtomicU64,
    browser: watch::Sender<Option<String>>,
    working: watch::Sender<bool>,
    decisions: Mutex<Option<mpsc::UnboundedSender<Decision>>>,
    forgets: Mutex<Option<mpsc::UnboundedSender<String>>>,
    splits: Mutex<Option<mpsc::UnboundedSender<Split>>>,
    retries: Mutex<Option<mpsc::UnboundedSender<()>>>,
    fills: Mutex<Option<mpsc::UnboundedSender<Filled>>>,
    turned_away: AtomicBool,
    again: watch::Sender<u64>,
    quitting: watch::Sender<bool>,
    quit_asked: watch::Sender<bool>,
    watching: Mutex<HashSet<u64>>,
    watched: watch::Sender<bool>,
    next_window: AtomicU64,
    reveals: Mutex<Reveals>,
}

#[derive(Debug, Default)]
struct Reveals {
    windows: HashMap<u64, mpsc::UnboundedSender<String>>,
    held: Option<Revealed>,
}

#[derive(Debug)]
struct Revealed {
    line: String,
    until: Instant,
}

#[derive(Debug, Default)]
struct Shown {
    rooms: HashMap<(String, String), String>,
    lines: VecDeque<String>,
    seq: u64,
    taken: Option<Taken>,
    behind: bool,
    answering: bool,
    apart: VecDeque<String>,
}

#[derive(Debug)]
struct Taken {
    pc: String,
    run: String,
    seq: u64,
}

/// The lines every window shows, the run of the daemon that showed them, and the number of the
/// last one, for another PC to show instead of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backlog {
    pub run: String,
    pub lines: Vec<String>,
    pub seq: u64,
}

/// What came of a line from another PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Followed {
    Shown,
    /// Not a line of the conversation, one the windows already show, or one from a PC whose
    /// backlog was already asked for.
    Passed,
    /// The windows here do not show that PC's backlog, so ask it for the backlog.
    Behind,
}

/// What the owner typed on a form card, by its id: the values by field, or `None` when they put
/// it off.
pub type Filled = (u64, Option<BTreeMap<String, Secret<String>>>);

/// One line every window shows, and the other PC whose window it came from, if it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub line: String,
    pub origin: Option<String>,
    /// The number of the line here, or of the last line before it when it is not kept.
    pub seq: u64,
}

impl AppChannel {
    /// Listens on a free port of 127.0.0.1 and returns it, so the daemon can tell windows.
    pub fn bind(token: Secret<String>) -> io::Result<(Self, SocketAddr)> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let (live, _) = broadcast::channel(LIVE);
        let channel = Self {
            id: ChannelId::parse(APP).map_err(|error| io::Error::other(error.to_string()))?,
            run: uuid::Uuid::now_v7().to_string(),
            token,
            build: build().to_owned(),
            still: STILL,
            reveal_for: REVEAL_FOR,
            listener: Mutex::new(Some(listener)),
            windows: Mutex::new(None),
            hub: Arc::new(Hub {
                shown: Mutex::new(Shown::default()),
                live,
                next_id: AtomicU64::new(0),
                browser: watch::channel(None).0,
                working: watch::channel(false).0,
                decisions: Mutex::new(None),
                forgets: Mutex::new(None),
                splits: Mutex::new(None),
                retries: Mutex::new(None),
                fills: Mutex::new(None),
                turned_away: AtomicBool::new(false),
                again: watch::channel(0).0,
                quitting: watch::channel(false).0,
                quit_asked: watch::channel(false).0,
                watching: Mutex::new(HashSet::new()),
                watched: watch::channel(false).0,
                next_window: AtomicU64::new(0),
                reveals: Mutex::new(Reveals::default()),
            }),
        };
        Ok((channel, address))
    }
}

impl AppChannel {
    /// Every line windows are shown from now on, for showing them on the other PCs too.
    pub fn published(&self) -> broadcast::Receiver<Published> {
        self.hub.live.subscribe()
    }

    /// Whether the owner can see the conversation in some window here, from now on. A window
    /// that disconnects does not count.
    pub fn watched(&self) -> watch::Receiver<bool> {
        self.hub.watched.subscribe()
    }

    /// Brings every window here to `at` once. With a window connected it is sent to them now.
    /// With none, the first window that connects within a short while takes it once it is
    /// caught up, so a window that comes later, or the same one again, is not moved. It is not
    /// kept in the conversation and no other PC hears it.
    pub fn reveal(&self, at: Spot) {
        let Ok(line) = serde_json::to_string(&ToWindow::Reveal { at }) else {
            return;
        };
        let mut reveals = self.hub.reveals();
        if reveals.windows.is_empty() {
            reveals.held = Some(Revealed {
                line,
                until: Instant::now() + self.reveal_for,
            });
            return;
        }
        reveals.held = None;
        for window in reveals.windows.values() {
            let _ = window.send(line.clone());
        }
    }

    /// Whether dotori is at work, as windows are told it, from now on. The main session's PC
    /// passes this to the other PCs.
    pub fn working_changes(&self) -> watch::Receiver<bool> {
        self.hub.working.subscribe()
    }

    /// Says that another PC answers now, so whatever the last one was working on is no longer
    /// shown as going on.
    pub fn answerer_changed(&self) {
        self.hub.working.send_replace(false);
    }

    /// Tells every window which PC holds the browser now.
    pub fn browser_at(&self, pc: String, here: bool) {
        if let Ok(line) = serde_json::to_string(&ToWindow::BrowserAt { pc, here }) {
            self.hub.browser.send_replace(Some(line));
        }
    }

    /// Serves the windows on other devices, such as phones, whose lines come in on `windows`,
    /// as it serves the windows on this PC. Give them before the channel runs.
    pub fn serve_windows(&self, windows: mpsc::UnboundedReceiver<Window>) {
        *self
            .windows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(windows);
    }

    /// This daemon's run, which numbers its lines. A restarted daemon numbers them anew.
    pub fn run_id(&self) -> &str {
        &self.run
    }

    /// Shows a line the windows of the PC `pc` were shown as line `seq` of its run `run`, once
    /// the windows here show that run's backlog.
    pub fn show_line(&self, line: &str, pc: &str, run: &str, seq: u64) -> Followed {
        let shown = serde_json::from_str::<ToWindow>(line).is_ok_and(|shown| {
            !matches!(
                shown,
                ToWindow::BrowserAt { .. }
                    | ToWindow::Live
                    | ToWindow::Working { .. }
                    | ToWindow::Named { .. }
                    | ToWindow::Reveal { .. }
                    | ToWindow::Again
            )
        });
        if !shown {
            return Followed::Passed;
        }
        let mut held = self.hub.held();
        let behind = held.behind;
        match held.taken.as_mut() {
            Some(taken) if taken.pc == pc && taken.run == run => {
                if seq <= taken.seq {
                    return Followed::Passed;
                }
                taken.seq = seq;
            }
            _ if behind => return Followed::Passed,
            _ => {
                held.behind = true;
                return Followed::Behind;
            }
        }
        self.hub.publish_held(&mut held, line.to_owned(), None);
        Followed::Shown
    }

    /// Says that the backlog asked for after [`Followed::Behind`] will not come, so the next
    /// line asks again.
    pub fn ask_failed(&self) {
        self.hub.held().behind = false;
    }

    /// The lines every window here shows now, for another PC.
    pub fn backlog(&self) -> Backlog {
        let held = self.hub.held();
        Backlog {
            run: self.run.clone(),
            lines: held.lines.iter().cloned().collect(),
            seq: held.seq,
        }
    }

    /// Says whether this PC answers the owner now. The lines its windows are shown while it
    /// does are its own, and another PC may never have seen them, as when the two PCs could not
    /// reach each other and each answered.
    pub fn answering(&self, answering: bool) {
        self.hub.held().answering = answering;
    }

    /// The lines shown here while this PC answered that no backlog taken since has held, for
    /// the PC that answers now to add to its own.
    pub fn own_lines(&self) -> Vec<String> {
        self.hub.held().apart.iter().cloned().collect()
    }

    /// Adds the lines another PC showed that the windows here lack, each after the lines here
    /// shown at or before it, and shows every window the result. A line that carries no time,
    /// such as a card's outcome, goes with the line before it. Says whether any was added.
    pub fn add_lines(&self, lines: Vec<String>) -> bool {
        let mut held = self.hub.held();
        let added = merged(&held.lines, lines);
        if added == held.lines {
            return false;
        }
        held.lines = added;
        drop(held);
        self.hub.again.send_modify(|again| *again += 1);
        true
    }

    /// Shows every window the backlog of the PC `pc` in place of what it showed, so windows on
    /// every PC show the same conversation even when this PC linked after it began.
    pub fn take_backlog(&self, pc: &str, backlog: Backlog) {
        let mut held = self.hub.held();
        held.apart.retain(|line| !backlog.lines.contains(line));
        let skip = backlog.lines.len().saturating_sub(BACKLOG);
        held.lines = backlog.lines.into_iter().skip(skip).collect();
        held.taken = Some(Taken {
            pc: pc.to_owned(),
            run: backlog.run,
            seq: backlog.seq,
        });
        held.behind = false;
        drop(held);
        self.hub.again.send_modify(|again| *again += 1);
    }

    /// Shows every window a call dotori wants the owner to allow first.
    pub fn ask(&self, id: u64, tool: String, input: String) {
        self.hub.publish(&ToWindow::Ask {
            id,
            tool,
            input,
            at: now_ms(),
        });
    }

    /// Shows every window what the owner decided about the call `id`.
    pub fn decided(&self, id: u64, ok: bool) {
        self.hub.publish(&ToWindow::Decided { id, ok });
    }

    /// Shows every window what came of the call `id`, in the words the main session hears.
    pub fn ran(&self, id: u64, text: String) {
        self.hub.publish(&ToWindow::Ran { id, text });
    }

    /// Shows every window that the call `id` no longer waits for the owner.
    pub fn lapsed(&self, id: u64) {
        self.hub.publish(&ToWindow::Lapsed { id });
    }

    /// Takes what the owner decided about the call `id` somewhere other than a window here, such
    /// as a chat room's card, as if they decided it in a window.
    pub fn decide(&self, id: u64, ok: bool) {
        self.hub.decide(Decision {
            id,
            ok,
            app_wide: false,
        });
    }

    /// What the owner decides in the windows here, from now on. Only the last caller hears.
    pub fn decisions(&self) -> mpsc::UnboundedReceiver<Decision> {
        let (decisions, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .decisions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(decisions);
        heard
    }

    /// Facts windows ask to offer for erasing, from now on. Only the last caller hears.
    pub fn forgets(&self) -> mpsc::UnboundedReceiver<String> {
        let (forgets, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .forgets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(forgets);
        heard
    }

    /// What the owner splits apart on the memory page, from now on. Only the last caller hears.
    pub fn splits(&self) -> mpsc::UnboundedReceiver<Split> {
        let (splits, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .splits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(splits);
        heard
    }

    /// What the owner asks to try again in the windows here, or in a chat room's card, from now
    /// on. Only the last caller hears.
    pub fn retries(&self) -> mpsc::UnboundedReceiver<()> {
        let (retries, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .retries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(retries);
        heard
    }

    /// What the owner types on form cards in the windows here, from now on. Only the last caller
    /// hears.
    pub fn fills(&self) -> mpsc::UnboundedReceiver<Filled> {
        let (fills, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .fills
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(fills);
        heard
    }

    /// Shows every window a form card that asks the owner to type something dotori keeps.
    pub fn form(&self, id: u64, form: Form) {
        self.hub.publish(&ToWindow::Form {
            id,
            form,
            at: now_ms(),
        });
    }

    /// Shows every window that the form card `id` no longer waits, and how it ended.
    pub fn form_closed(&self, id: u64, closed: Closed) {
        self.hub.publish(&ToWindow::FormClosed { id, closed });
    }

    /// Takes the owner's ask to try again somewhere other than a window here, such as a chat
    /// room's card, as if they asked in a window.
    pub fn retry(&self) {
        self.hub.retry();
    }

    /// Tells every window that dotori is quitting, and every window that connects from now on,
    /// so each closes at once. Done once every window connection has ended.
    pub async fn quit(&self) {
        self.hub.quitting.send_replace(true);
        self.hub.quitting.closed().await;
    }

    /// Done once a window asked dotori to quit.
    pub fn quit_asked(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut asked = self.hub.quit_asked.subscribe();
        async move {
            let _ = asked.wait_for(|asked| *asked).await;
        }
    }

    /// Tells every window what the place of `channel`'s lines at `place` is called now.
    pub fn named(&self, channel: String, place: String, room: Option<RoomName>) {
        let Ok(line) = serde_json::to_string(&ToWindow::Named {
            channel: channel.clone(),
            place: place.clone(),
            room,
        }) else {
            return;
        };
        let mut shown = self.hub.held();
        shown.rooms.insert((channel, place), line.clone());
        if shown.rooms.len() > BACKLOG {
            let places = places(&shown.lines);
            shown.rooms.retain(|place, _| places.contains(place));
        }
        let _ = self.hub.live.send(Published {
            line,
            origin: None,
            seq: shown.seq,
        });
    }

    /// The channels and places of the other channels' lines windows are shown now.
    pub fn shown_places(&self) -> HashSet<(String, String)> {
        places(
            &self
                .hub
                .shown
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .lines,
        )
    }

    /// Puts lines said before dotori started ahead of everything windows are shown, without
    /// sending them to the other PCs.
    pub fn show_earlier(&self, lines: &[ToWindow]) {
        let mut shown = self
            .hub
            .shown
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let backlog = &mut shown.lines;
        let room = BACKLOG.saturating_sub(backlog.len());
        let earlier: Vec<String> = lines
            .iter()
            .filter_map(|line| serde_json::to_string(line).ok())
            .collect();
        for line in earlier.into_iter().rev().take(room) {
            backlog.push_front(line);
        }
    }

    /// Words the owner already saw in a window here, ready to hand to the agent. `at` is when
    /// the owner said them.
    pub fn incoming(&self, content: Content, at: Option<SystemTime>) -> Incoming {
        self.hub.incoming(content, at)
    }

    /// What the owner said in a window on the PC `origin`, shown here as if said in a window
    /// here, and ready to hand to the agent.
    pub fn heard_elsewhere(
        &self,
        content: Content,
        origin: String,
        at: Option<SystemTime>,
    ) -> Option<Incoming> {
        let Ok(line) = serde_json::to_string(&owner_line(&content)) else {
            return None;
        };
        self.hub.publish_line(line, Some(origin));
        Some(self.hub.incoming(content, at))
    }
}

impl Hub {
    fn forget(&self, id: String) {
        if let Some(forgets) = self
            .forgets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = forgets.send(id);
        }
    }

    fn split(&self, split: Split) {
        if let Some(splits) = self
            .splits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = splits.send(split);
        }
    }

    fn retry(&self) {
        if let Some(retries) = self
            .retries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = retries.send(());
        }
    }

    fn fill(&self, filled: Filled) {
        if let Some(fills) = self
            .fills
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = fills.send(filled);
        }
    }

    fn decide(&self, decision: Decision) {
        if let Some(decisions) = self
            .decisions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = decisions.send(decision);
        }
    }

    fn publish(&self, event: &ToWindow) {
        let Ok(line) = serde_json::to_string(event) else {
            return;
        };
        self.publish_line(line, None);
    }

    fn incoming(&self, content: Content, at: Option<SystemTime>) -> Incoming {
        Incoming {
            id: self.message_id(),
            place: Place::new(MAIN),
            sender_id: ExternalUserId::new(OWNER),
            sender_name: String::from(OWNER),
            content,
            audience: Audience::Owner,
            at,
            pc: None,
        }
    }

    fn watch(&self, window: u64, watched: bool) {
        let mut watching = self
            .watching
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if watched {
            watching.insert(window);
        } else {
            watching.remove(&window);
        }
        self.watched.send_replace(!watching.is_empty());
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.shown
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn publish_line(&self, line: String, origin: Option<String>) {
        let mut held = self.held();
        if held.answering && origin.is_none() {
            if held.apart.len() == BACKLOG {
                held.apart.pop_front();
            }
            held.apart.push_back(line.clone());
        }
        self.publish_held(&mut held, line, origin);
    }

    fn publish_held(&self, shown: &mut Shown, line: String, origin: Option<String>) {
        let backlog = &mut shown.lines;
        if backlog.len() == BACKLOG {
            backlog.pop_front();
        }
        backlog.push_back(line.clone());
        shown.seq += 1;
        let _ = self.live.send(Published {
            line,
            origin,
            seq: shown.seq,
        });
    }

    fn reveals(&self) -> std::sync::MutexGuard<'_, Reveals> {
        self.reveals
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn join(
        &self,
        window: u64,
        reveals: Option<&mpsc::UnboundedSender<String>>,
    ) -> (Vec<String>, broadcast::Receiver<Published>, Option<String>) {
        let revealed = reveals.and_then(|reveals| {
            let mut kept = self.reveals();
            kept.windows.insert(window, reveals.clone());
            kept.held
                .take()
                .filter(|revealed| Instant::now() < revealed.until)
                .map(|revealed| revealed.line)
        });
        let shown = self.held();
        let first = shown.rooms.values().chain(&shown.lines).cloned().collect();
        (first, self.live.subscribe(), revealed)
    }

    fn leave(&self, window: u64) {
        self.reveals().windows.remove(&window);
    }

    fn message_id(&self) -> ExternalMessageId {
        let millis = now_ms();
        let n = self.next_id.fetch_add(1, Ordering::Relaxed);
        ExternalMessageId::new(format!("{millis}-{n}"))
    }
}

impl Channel for AppChannel {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        let listener = self
            .listener
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        Box::pin(async move {
            let Some(listener) = listener else {
                return Err(ChannelError {
                    detail: String::from("the app channel is already running"),
                });
            };
            let listener = TcpListener::from_std(listener).map_err(failed)?;
            let mut away = self
                .windows
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
            let mut windows = JoinSet::new();
            loop {
                let accepted = tokio::select! {
                    accepted = listener.accept() => accepted,
                    window = next_away(&mut away) => {
                        while windows.try_join_next().is_some() {}
                        if windows.len() < WINDOWS {
                            windows.spawn(serve_window(
                                window,
                                self.still,
                                Arc::clone(&self.hub),
                                Arc::clone(&inbox),
                            ));
                        }
                        continue;
                    }
                };
                let Ok((stream, _)) = accepted else {
                    time::sleep(ACCEPT_PAUSE).await;
                    continue;
                };
                while windows.try_join_next().is_some() {}
                if windows.len() >= WINDOWS {
                    drop(stream);
                    continue;
                }
                windows.spawn(serve(
                    stream,
                    Gate {
                        token: self.token.clone(),
                        build: self.build.clone(),
                        still: self.still,
                    },
                    Arc::clone(&self.hub),
                    Arc::clone(&inbox),
                ));
            }
        })
    }

    fn private_place(&self) -> Place {
        Place::new(MAIN)
    }

    fn deliver(&self, _place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.hub.publish(&ToWindow::Reply {
            text: content.as_str().to_owned(),
            files: content
                .attachments()
                .iter()
                .map(|attachment| attachment.path.clone())
                .collect(),
            at: now_ms(),
        });
        Box::pin(async { Ok(()) })
    }
}

impl AppWindow for AppChannel {
    fn working(&self, busy: bool) {
        self.hub.working.send_replace(busy);
    }

    fn failed(&self, failure: Failure, detail: String, _: Option<Origin>) {
        self.hub.publish(&ToWindow::ModelFailed {
            failure,
            detail,
            at: now_ms(),
        });
    }

    fn retried(&self) {
        self.hub.publish(&ToWindow::Retried);
    }

    fn show(&self, traffic: Traffic) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.hub.publish(&ToWindow::Traffic {
            channel: traffic.address.channel.as_str().to_owned(),
            place: traffic.address.place.as_str().to_owned(),
            who: traffic.who,
            text: traffic.text,
            at: now_ms(),
        });
        Box::pin(async { Ok(()) })
    }
}

fn merged(ours: &VecDeque<String>, theirs: Vec<String>) -> VecDeque<String> {
    let known: HashSet<&str> = ours.iter().map(String::as_str).collect();
    let mut when = i64::MIN;
    let mut missing = Vec::new();
    for line in theirs {
        when = at_of(&line).unwrap_or(when);
        if !known.contains(line.as_str()) {
            missing.push((when, line));
        }
    }
    let mut missing = missing.into_iter().peekable();
    let mut lines = VecDeque::with_capacity(ours.len() + missing.len());
    for line in ours {
        if let Some(at) = at_of(line) {
            while let Some((_, earlier)) = missing.next_if(|(when, _)| *when < at) {
                lines.push_back(earlier);
            }
        }
        lines.push_back(line.clone());
    }
    lines.extend(missing.map(|(_, line)| line));
    let skip = lines.len().saturating_sub(BACKLOG);
    lines.drain(..skip);
    lines
}

fn at_of(line: &str) -> Option<i64> {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()?
        .get("at")?
        .as_i64()
        .filter(|at| *at > 0)
}

fn places(lines: &VecDeque<String>) -> HashSet<(String, String)> {
    lines
        .iter()
        .filter_map(|line| match serde_json::from_str(line) {
            Ok(ToWindow::Traffic { channel, place, .. }) => Some((channel, place)),
            _ => None,
        })
        .collect()
}

fn owner_line(content: &Content) -> ToWindow {
    ToWindow::Owner {
        text: content.as_str().to_owned(),
        files: content
            .attachments()
            .iter()
            .map(|attachment| attachment.path.clone())
            .collect(),
        quote: content.quote().map(QuoteForm::of),
        at: now_ms(),
    }
}

fn failed(error: io::Error) -> ChannelError {
    ChannelError {
        detail: error.to_string(),
    }
}

async fn next_away(away: &mut Option<mpsc::UnboundedReceiver<Window>>) -> Window {
    if let Some(window) = away.as_mut() {
        if let Some(window) = window.recv().await {
            return window;
        }
        *away = None;
    }
    std::future::pending().await
}

#[cfg(test)]
#[path = "app.test.rs"]
mod tests;
