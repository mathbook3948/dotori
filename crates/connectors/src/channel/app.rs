use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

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
use dotori_core::message::Attachment;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Place;
use dotori_core::tool::Origin;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

use crate::attachment;
use crate::channel::form::Closed;
use crate::channel::form::Form;
use crate::channel::naming::RoomName;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time;

use crate::llm::failure::FailureForm;
use crate::quote::QuoteForm;

/// The channel id of the app. Everyone who reaches it is the owner.
pub const APP: &str = "app";
/// The only place in the app. Every window shows the same conversation.
pub const MAIN: &str = "main";
const OWNER: &str = "owner";
const BACKLOG: usize = 500;
const LIVE: usize = 1024;
const MAX_LINE: u64 = 256 * 1024;
const HELLO_WAIT: Duration = Duration::from_secs(5);
const WINDOWS: usize = 32;
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);
/// How often the daemon tells each window again whether it is working, so a window that hears
/// nothing for a few of these knows the link is dead even while the connection stays open.
pub const STILL: Duration = Duration::from_secs(15);

/// The first line a window sends. Without the right token the daemon hangs up. A window that
/// names its `build` is answered with a [`Welcome`] before anything else, and hung up on after
/// it when the daemon runs another build.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub token: Secret<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// The connection only asks dotori to quit, as an update does before it puts the new
    /// version in place. It gets no lines a window would, only [`ToWindow::Quitting`] once
    /// dotori quits, so it can wait for that answer without leaving lines unread.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quit: bool,
}

/// The daemon's first line to a window that named its build: the build the daemon runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub build: String,
}

/// The build of dotori this process runs: the size and change time its program file had when
/// this was first asked, so a program rebuilt since then reads as another build. Ask it as the
/// process starts.
pub fn build() -> &'static str {
    static BUILD: OnceLock<String> = OnceLock::new();
    BUILD.get_or_init(|| {
        let file = std::env::current_exe().and_then(std::fs::metadata);
        let Ok(file) = file else {
            return String::new();
        };
        let changed = file
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_nanos());
        format!("{}-{changed}", file.len())
    })
}

/// What a window sends after its hello, one JSON object per line.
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FromWindow {
    /// `files` are absolute paths on this PC, sent with the text. `quote` is the earlier line
    /// the owner answers, when they picked one.
    Say {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quote: Option<QuoteForm>,
    },
    /// The owner allows (`ok`) or declines a call dotori asked about. With `app_wide`, the owner
    /// also lets dotori act on that app from now on without asking.
    Decide {
        id: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        app_wide: bool,
    },
    /// A window asks to offer a fact for erasing, with the owner's OK on a card. It is not the
    /// owner's words to the agent.
    ForgetFact { id: String },
    /// The owner takes a fact back out of the fact that absorbed it, on the memory page. It is
    /// not the owner's words to the agent.
    SplitFact { id: String },
    /// The owner splits another name back off into the person, place or thing it was, on the
    /// memory page. It is not the owner's words to the agent.
    SplitAlias { id: String },
    /// The owner takes a person, place or thing out of a group, on the memory page. It is not
    /// the owner's words to the agent.
    LeaveGroup { entity: String, group: String },
    /// The owner splits another name of a group back off into the group it was, on the memory
    /// page. It is not the owner's words to the agent.
    SplitGroupName { id: String },
    /// The owner asks to call the model again after it failed.
    Retry,
    /// What the owner typed on the form card `id`, by field, or `None` when they put it off.
    Fill {
        id: u64,
        values: Option<BTreeMap<String, Secret<String>>>,
    },
}

/// What the daemon sends to every window, one JSON object per line.
/// A window that connects first gets the recent backlog, then everything live.
/// A window that falls too far behind is hung up on, so it reconnects and reads the backlog.
/// The lines of the conversation carry `at`, when the first PC showed them, in milliseconds since
/// the Unix epoch, or 0 from a dotori that did not say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToWindow {
    /// What the owner wrote in some window, the paths of the files sent with it, and the
    /// earlier line it answers.
    Owner {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quote: Option<QuoteForm>,
        #[serde(default)]
        at: i64,
    },
    /// What dotori answered in the app, and the paths of the files it sent with it.
    Reply {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default)]
        at: i64,
    },
    /// What the chat app calls the place of the lines of `channel` at `place` now, or `None`
    /// when it cannot tell. Sent once a place is looked up and again when its name changes, and
    /// a window keeps the last one per place. Every window that connects gets them before the
    /// backlog. Another PC passes them over, as its own daemon names the places for its windows.
    Named {
        channel: String,
        place: String,
        room: Option<RoomName>,
    },
    /// A message or reply on another channel, such as Slack.
    Traffic {
        channel: String,
        place: String,
        who: String,
        text: String,
        #[serde(default)]
        at: i64,
    },
    /// dotori wants to call a tool that acts toward other people, and waits for the owner.
    Ask {
        id: u64,
        tool: String,
        input: String,
        #[serde(default)]
        at: i64,
    },
    /// The owner allowed or declined what dotori asked about.
    Decided { id: u64, ok: bool },
    /// What dotori asked about no longer waits, so the owner's answer came too late.
    Lapsed { id: u64 },
    /// What came of the call `id` once the owner decided, as the main session hears it on the
    /// decision channel, so the card can show it.
    Ran { id: u64, text: String },
    /// Which of the owner's PCs holds the browser now. Sent only while PCs are linked, and never
    /// kept in the conversation.
    BrowserAt { pc: String, here: bool },
    /// Everything before this came from the backlog, and what follows happens now. Sent once to
    /// each window, so it can let new lines move in without moving the history.
    Live,
    /// Whether dotori is at work now, thinking or running tools. Sent to a window when it
    /// connects, whenever it changes, and again every [`STILL`], and never kept in the
    /// conversation.
    Working { busy: bool },
    /// The model could not answer. The owner can try again until something comes after it.
    ModelFailed {
        #[serde(with = "FailureForm")]
        failure: Failure,
        detail: String,
        #[serde(default)]
        at: i64,
    },
    /// The owner's ask to try again was taken, so the model is called again.
    Retried,
    /// dotori asks the owner to type something it keeps, on a card. What they type goes back
    /// with [`FromWindow::Fill`].
    Form {
        id: u64,
        form: Form,
        #[serde(default)]
        at: i64,
    },
    /// The form card `id` no longer waits, and how it ended.
    FormClosed { id: u64, closed: Closed },
    /// Everything shown so far is dropped, and the backlog follows again, as when this PC took
    /// the conversation from the PC that runs the main session.
    Again,
    /// dotori is quitting, so the window closes now instead of waiting to reconnect. The last
    /// line a window hears, never kept in the conversation.
    Quitting,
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
    listener: Mutex<Option<std::net::TcpListener>>,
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
            listener: Mutex::new(Some(listener)),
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

    fn join(&self) -> (Vec<String>, broadcast::Receiver<Published>) {
        let shown = self.held();
        let first = shown.rooms.values().chain(&shown.lines).cloned().collect();
        (first, self.live.subscribe())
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
            let mut windows = JoinSet::new();
            loop {
                let Ok((stream, _)) = listener.accept().await else {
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

struct Gate {
    token: Secret<String>,
    build: String,
    still: Duration,
}

async fn serve(stream: TcpStream, gate: Gate, hub: Arc<Hub>, inbox: Arc<dyn Inbox>) {
    let (read, mut write) = stream.into_split();
    let mut reader = BufReader::new(read);
    let mut line = Vec::new();
    let mut quitting = hub.quitting.subscribe();
    let greeted = tokio::select! {
        biased;
        () = quits(&mut quitting) => {
            say_quitting(&mut write).await;
            return;
        }
        greeted = time::timeout(HELLO_WAIT, next_line(&mut reader, &mut line)) => greeted,
    };
    let hello = match greeted {
        Ok(Ok(true)) => serde_json::from_slice::<Hello>(&line).ok(),
        _ => None,
    };
    let Some(hello) = hello.filter(|hello| hello.token == gate.token) else {
        return;
    };
    if let Some(theirs) = hello.build {
        let Ok(welcome) = serde_json::to_string(&Welcome {
            build: gate.build.clone(),
        }) else {
            return;
        };
        if send(&mut write, &welcome).await.is_err() {
            return;
        }
        if theirs != gate.build {
            if !hub.turned_away.swap(true, Ordering::Relaxed) {
                eprintln!(
                    "dotori: a window from another build of dotori connected, so it is turned \
                     away; quit dotori and start it again"
                );
            }
            return;
        }
    }
    if hello.quit {
        hub.quit_asked.send_replace(true);
        quits(&mut quitting).await;
        say_quitting(&mut write).await;
        return;
    }
    let mut still = time::interval_at(time::Instant::now() + gate.still, gate.still);
    still.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    let mut browser = hub.browser.subscribe();
    let mut working = hub.working.subscribe();
    let mut again = hub.again.subscribe();
    again.mark_unchanged();
    let joining = Arc::clone(&hub);
    let sending = async move {
        let mut live = catch_up(&joining, &mut write, &mut browser, &mut working).await?;
        loop {
            tokio::select! {
                biased;
                () = quits(&mut quitting) => {
                    say_quitting(&mut write).await;
                    return Ok(());
                }
                changed = again.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    if let Ok(line) = serde_json::to_string(&ToWindow::Again) {
                        send(&mut write, &line).await?;
                    }
                    live = catch_up(&joining, &mut write, &mut browser, &mut working).await?;
                }
                published = live.recv() => match published {
                    Ok(published) => send(&mut write, &published.line).await?,
                    Err(RecvError::Lagged(_) | RecvError::Closed) => {
                        return Ok::<(), io::Error>(());
                    }
                },
                changed = browser.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let now = browser.borrow_and_update().clone();
                    if let Some(line) = now {
                        send(&mut write, &line).await?;
                    }
                }
                changed = working.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let busy = *working.borrow_and_update();
                    if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
                        send(&mut write, &line).await?;
                    }
                }
                _ = still.tick() => {
                    let busy = *working.borrow_and_update();
                    if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
                        send(&mut write, &line).await?;
                    }
                }
            }
        }
    };
    let receiving = async {
        while let Ok(true) = next_line(&mut reader, &mut line).await {
            let (text, files, quote) = match serde_json::from_slice::<FromWindow>(&line) {
                Ok(FromWindow::Say { text, files, quote }) => (text, files, quote),
                Ok(FromWindow::Decide { id, ok, app_wide }) => {
                    hub.decide(Decision { id, ok, app_wide });
                    continue;
                }
                Ok(FromWindow::ForgetFact { id }) => {
                    hub.forget(id);
                    continue;
                }
                Ok(FromWindow::SplitFact { id }) => {
                    hub.split(Split::Fact(id));
                    continue;
                }
                Ok(FromWindow::SplitAlias { id }) => {
                    hub.split(Split::Alias(id));
                    continue;
                }
                Ok(FromWindow::LeaveGroup { entity, group }) => {
                    hub.split(Split::Group { entity, group });
                    continue;
                }
                Ok(FromWindow::SplitGroupName { id }) => {
                    hub.split(Split::GroupName(id));
                    continue;
                }
                Ok(FromWindow::Retry) => {
                    hub.retry();
                    continue;
                }
                Ok(FromWindow::Fill { id, values }) => {
                    hub.fill((id, values));
                    continue;
                }
                Err(_) => continue,
            };
            let Ok(content) = Content::with_attachments(text, described(files).await) else {
                continue;
            };
            let content = content.quoting(quote.map(QuoteForm::into_quote));
            hub.publish(&owner_line(&content));
            if inbox
                .push(hub.incoming(content, Some(SystemTime::now())))
                .await
                .is_err()
            {
                return;
            }
        }
    };
    tokio::select! {
        _ = sending => {}
        () = receiving => {}
    }
}

async fn quits(quitting: &mut watch::Receiver<bool>) {
    let _ = quitting.wait_for(|quitting| *quitting).await;
}

async fn say_quitting(write: &mut OwnedWriteHalf) {
    if let Ok(line) = serde_json::to_string(&ToWindow::Quitting) {
        let _ = send(write, &line).await;
    }
}

async fn catch_up(
    hub: &Hub,
    write: &mut OwnedWriteHalf,
    browser: &mut watch::Receiver<Option<String>>,
    working: &mut watch::Receiver<bool>,
) -> io::Result<broadcast::Receiver<Published>> {
    let (backlog, live) = hub.join();
    for line in backlog {
        send(write, &line).await?;
    }
    let now = browser.borrow_and_update().clone();
    if let Some(line) = now {
        send(write, &line).await?;
    }
    let busy = *working.borrow_and_update();
    if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
        send(write, &line).await?;
    }
    if let Ok(line) = serde_json::to_string(&ToWindow::Live) {
        send(write, &line).await?;
    }
    Ok(live)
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

async fn described(files: Vec<String>) -> Vec<Attachment> {
    if files.is_empty() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(move || {
        files
            .iter()
            .filter_map(|path| attachment::describe(Path::new(path)).ok())
            .collect()
    })
    .await
    .unwrap_or_default()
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

async fn next_line(reader: &mut BufReader<OwnedReadHalf>, line: &mut Vec<u8>) -> io::Result<bool> {
    line.clear();
    let read = (&mut *reader)
        .take(MAX_LINE + 1)
        .read_until(b'\n', line)
        .await?;
    if read == 0 {
        return Ok(false);
    }
    if line.len() as u64 > MAX_LINE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
    }
    Ok(true)
}

async fn send(write: &mut tokio::net::tcp::OwnedWriteHalf, line: &str) -> io::Result<()> {
    write.write_all(line.as_bytes()).await?;
    write.write_all(b"\n").await
}

fn failed(error: io::Error) -> ChannelError {
    ChannelError {
        detail: error.to_string(),
    }
}

#[cfg(test)]
#[path = "app.test.rs"]
mod tests;
