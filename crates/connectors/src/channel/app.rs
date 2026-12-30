use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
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
use dotori_link::door;
use dotori_link::door::Door;
use dotori_link::door::Doorway;
use dotori_link::door::Name;
use dotori_link::form::Closed;
use dotori_link::form::Form;
use dotori_link::notice::Seat;
use dotori_link::quote::QuoteForm;
use dotori_link::room::RoomName;
use dotori_link::window::AskFace;
use dotori_link::window::FormFace;
use dotori_link::window::JobNow;
use dotori_link::window::Persona;
use dotori_link::window::RanFace;
use dotori_link::window::STILL;
use dotori_link::window::Spot;
use dotori_link::window::ToWindow;
use dotori_link::window::TopicInfo;
use dotori_link::window::build;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

use tokio::sync::Notify;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::peer::hub::Window;
use serving::Gate;
use serving::serve;
use serving::serve_window;

/// The channel id of the app. Everyone who reaches it is the owner.
pub const APP: &str = "app";
/// The default place in the app, used for the unnamed default conversation.
pub const MAIN: &str = "main";
const OWNER: &str = "owner";
const BACKLOG: usize = 500;
const LIVE: usize = 1024;
const WINDOWS: usize = 32;
const PHONES: usize = 8;
const JOBS: usize = 32;
const REVEAL_FOR: Duration = Duration::from_secs(30);
const PREVIEW_CHARS: usize = 80;

/// Maps an app channel [`Place`] to its topic id (`None` for the default conversation).
pub fn topic_of_place(place: &Place) -> Option<String> {
    let raw = place.as_str();
    if raw == MAIN {
        None
    } else {
        Some(raw.to_owned())
    }
}

/// Maps a topic id (`None` for the default conversation) to an app channel [`Place`].
pub fn place_of_topic(topic: Option<&str>) -> Place {
    Place::new(topic.unwrap_or(MAIN))
}

/// One named topic known to the daemon, without runtime preview or unread state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopicMeta {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
    /// Where the owner put it among the topics, or `None` while they have not placed it.
    pub place: Option<i64>,
    /// What the owner told the assistant to keep in it, or empty.
    pub instructions: String,
}

/// A topic action requested by a connected window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TopicAction {
    Add {
        window: u64,
        name: String,
    },
    Remove {
        id: String,
    },
    /// Every topic in the order the owner put them in.
    Arrange {
        ids: Vec<String>,
    },
    /// What the owner wrote for the assistant to keep in a topic, or in the default conversation.
    Instruct {
        id: Option<String>,
        instructions: String,
    },
}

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

/// The app channel on the daemon's side. Windows connect over the daemon's [`Door`], whose
/// secret the daemon writes where only the user can read it.
#[derive(Debug)]
pub struct AppChannel {
    id: ChannelId,
    run: String,
    build: String,
    still: Duration,
    reveal_for: Duration,
    doorway: Mutex<Option<Doorway>>,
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

const NAMES_KEPT: usize = 256;
const NAME_LONGEST: usize = 64;

#[derive(Debug, Default)]
struct Named {
    taking: HashSet<String>,
    taken: VecDeque<String>,
    arrived: VecDeque<(String, i64)>,
    shown: VecDeque<String>,
}

impl Named {
    fn take(&mut self, id: String) {
        keep_name(&mut self.taken, id);
    }

    fn arrive(&mut self, id: &str) {
        if self.arrived.iter().any(|(known, _)| known == id) {
            return;
        }
        if self.arrived.len() == NAMES_KEPT {
            self.arrived.pop_front();
        }
        self.arrived.push_back((id.to_owned(), now_ms()));
    }

    fn show(&mut self, id: String) -> bool {
        keep_name(&mut self.shown, id)
    }
}

fn keep_name(names: &mut VecDeque<String>, id: String) -> bool {
    if names.contains(&id) {
        return false;
    }
    if names.len() == NAMES_KEPT {
        names.pop_front();
    }
    names.push_back(id);
    true
}

/// A line shown here that the PC answering the owner may lack, and the id of the owner's message
/// it shows, if it shows one. The same message can read differently on two PCs, so its id tells
/// that a line is there already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnLine {
    pub line: String,
    pub said: Option<String>,
}

/// Which PC answers the owner.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Answerer {
    /// No PC is settled as the one that answers.
    Nobody,
    /// This PC, as when it runs alone.
    #[default]
    Here,
    /// The linked PC with this key.
    Pc(String),
}

#[derive(Debug, Default)]
struct Work {
    told: HashMap<(Answerer, Option<String>), bool>,
    answerer: Answerer,
    last: Answerer,
}

#[derive(Debug, Default)]
struct TopicsState {
    default_instructions: String,
    initialized: bool,
    known: Vec<TopicMeta>,
    last: HashMap<Option<String>, (String, i64)>,
    unread: unread::Unread,
}

#[derive(Debug)]
struct Hub {
    shown: Mutex<HashMap<Option<String>, Shown>>,
    rooms: Mutex<HashMap<(String, String), String>>,
    answering: AtomicBool,
    live: broadcast::Sender<Published>,
    browser: watch::Sender<Option<String>>,
    persona: watch::Sender<Option<String>>,
    topics_line: watch::Sender<Option<String>>,
    topics_state: Mutex<TopicsState>,
    topic_actions: Mutex<Option<mpsc::UnboundedSender<TopicAction>>>,
    switchers: Mutex<HashMap<u64, mpsc::UnboundedSender<Option<String>>>>,
    window_topics: Mutex<HashMap<u64, Option<String>>>,
    working: watch::Sender<BTreeMap<Option<String>, bool>>,
    work: Mutex<Work>,
    jobs: watch::Sender<BTreeMap<String, JobNow>>,
    decisions: Mutex<Option<mpsc::UnboundedSender<Decision>>>,
    forgets: Mutex<Option<mpsc::UnboundedSender<String>>>,
    splits: Mutex<Option<mpsc::UnboundedSender<Split>>>,
    retries: Mutex<Option<mpsc::UnboundedSender<Option<String>>>>,
    job_stops: Mutex<Option<mpsc::UnboundedSender<String>>>,
    job_stop_failed: broadcast::Sender<String>,
    fills: Mutex<Option<mpsc::UnboundedSender<Filled>>>,
    turned_away: AtomicBool,
    again: watch::Sender<BTreeMap<Option<String>, u64>>,
    quitting: watch::Sender<bool>,
    quit_asked: watch::Sender<bool>,
    watching: Mutex<HashMap<u64, Option<String>>>,
    watched: watch::Sender<bool>,
    next_window: AtomicU64,
    reveals: Mutex<Reveals>,
    screen: Mutex<Option<ScreenDoor>>,
    keeping: Mutex<Option<Arc<dyn Keeping>>>,
    seeking: OnceLock<Arc<dyn Seeking>>,
    phones: Mutex<HashMap<u64, Phone>>,
    staying: watch::Sender<HashSet<String>>,
    named: Mutex<Named>,
    here: Mutex<Option<String>>,
    named_let_go: Notify,
    seats: Mutex<Option<mpsc::UnboundedSender<Seated>>>,
    shape: Mutex<fn(ToWindow) -> Option<ToWindow>>,
}

#[derive(Debug)]
struct Phone {
    id: String,
    stays: bool,
    lines: mpsc::UnboundedSender<String>,
}

/// Where the phone `phone`, by its public key in hex, wants its notifications pushed while it
/// sleeps, or `None` when it no longer wants them pushed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seated {
    pub phone: String,
    pub push: Option<Seat>,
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
    lines: VecDeque<String>,
    seq: u64,
    taken: Option<Taken>,
    behind: bool,
    apart: VecDeque<OwnLine>,
}

#[derive(Debug)]
struct Taken {
    pc: String,
    run: String,
    seq: u64,
}

/// The lines every window shows for a topic, the run of the daemon that showed them, and the
/// number of the last one, for another PC to show instead of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backlog {
    pub run: String,
    pub lines: Vec<String>,
    pub seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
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

/// One line windows show for a topic, and the other PC whose window it came from, if it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub line: String,
    pub origin: Option<String>,
    /// The number of the line here, or of the last line before it when it is not kept.
    pub seq: u64,
    /// The id of the owner's message the line shows, if it shows one.
    pub said: Option<String>,
    /// The topic the line belongs to (`None` for the default conversation).
    pub topic: Option<String>,
    /// The lines the default conversation shows for it, when it belongs to another topic.
    pub in_main: Vec<String>,
}

impl AppChannel {
    /// Opens the daemon's door on a free port of 127.0.0.1 and returns it, so the daemon can
    /// tell windows.
    pub fn bind() -> io::Result<(Self, Door)> {
        let (door, doorway) = door::open(Name::Daemon)?;
        let (live, _) = broadcast::channel(LIVE);
        let channel = Self {
            id: ChannelId::parse(APP).map_err(|error| io::Error::other(error.to_string()))?,
            run: uuid::Uuid::now_v7().to_string(),
            build: build().to_owned(),
            still: STILL,
            reveal_for: REVEAL_FOR,
            doorway: Mutex::new(Some(doorway)),
            windows: Mutex::new(None),
            hub: Arc::new(Hub {
                shown: Mutex::new(HashMap::new()),
                rooms: Mutex::new(HashMap::new()),
                answering: AtomicBool::new(false),
                live,
                browser: watch::channel(None).0,
                persona: watch::channel(None).0,
                topics_line: watch::channel(None).0,
                topics_state: Mutex::new(TopicsState::default()),
                topic_actions: Mutex::new(None),
                switchers: Mutex::new(HashMap::new()),
                window_topics: Mutex::new(HashMap::new()),
                working: watch::channel(BTreeMap::new()).0,
                work: Mutex::default(),
                jobs: watch::channel(BTreeMap::new()).0,
                decisions: Mutex::new(None),
                forgets: Mutex::new(None),
                splits: Mutex::new(None),
                retries: Mutex::new(None),
                job_stops: Mutex::new(None),
                job_stop_failed: broadcast::channel(64).0,
                fills: Mutex::new(None),
                turned_away: AtomicBool::new(false),
                again: watch::channel(BTreeMap::new()).0,
                quitting: watch::channel(false).0,
                quit_asked: watch::channel(false).0,
                watching: Mutex::new(HashMap::new()),
                watched: watch::channel(false).0,
                next_window: AtomicU64::new(0),
                reveals: Mutex::new(Reveals::default()),
                screen: Mutex::new(None),
                keeping: Mutex::new(None),
                seeking: OnceLock::new(),
                named: Mutex::new(Named::default()),
                here: Mutex::new(None),
                named_let_go: Notify::new(),
                shape: Mutex::new(Some),
                phones: Mutex::new(HashMap::new()),
                staying: watch::Sender::default(),
                seats: Mutex::new(None),
            }),
        };
        Ok((channel, door))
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

    /// Whether some window here is currently watching `topic`.
    pub fn watched_topic(&self, topic: Option<&str>) -> bool {
        self.hub.is_watched_topic(&topic.map(str::to_owned))
    }

    /// Whether some window here shows `line` of `topic` to the owner now, in the topic or, for a
    /// card, in the default conversation.
    pub fn sees(&self, topic: Option<&str>, line: &ToWindow) -> bool {
        self.hub.sees(&topic.map(str::to_owned), line)
    }

    /// What windows ask to change about topics, from now on. Only the last caller hears.
    pub fn topic_actions(&self) -> mpsc::UnboundedReceiver<TopicAction> {
        let (actions, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .topic_actions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(actions);
        heard
    }

    /// The ids of all active named topics this PC currently knows of.
    pub fn known_topics(&self) -> Vec<String> {
        self.hub
            .topics_state()
            .known
            .iter()
            .map(|meta| meta.id.clone())
            .collect()
    }

    /// Tells every window what the owner told the assistant to keep in the default conversation.
    pub fn set_default_instructions(&self, instructions: String) {
        let mut state = self.hub.topics_state();
        state.default_instructions = instructions;
        self.hub.broadcast_topics(&state);
    }

    /// Replaces the known named topics and broadcasts the updated list to every window. Any
    /// window currently viewing a topic that no longer exists is returned to the default topic.
    pub fn set_topics(&self, topics: Vec<TopicMeta>) {
        let valid: HashSet<String> = topics.iter().map(|topic| topic.id.clone()).collect();
        let named = |list: &[TopicMeta], topic: &TopicMeta| {
            list.iter()
                .any(|other| other.id == topic.id && other.name == topic.name)
        };
        let mut in_main = HashSet::new();
        let stranded: Vec<u64> = {
            let mut state = self.hub.topics_state();
            state.initialized = true;
            in_main.extend(
                state
                    .known
                    .iter()
                    .filter(|known| !named(&topics, known))
                    .chain(topics.iter().filter(|topic| !named(&state.known, topic)))
                    .map(|changed| Some(changed.id.clone())),
            );
            state.known = topics;
            state.unread.keep(|id| valid.contains(id));
            self.hub.broadcast_topics(&state);
            self.hub
                .window_topics()
                .iter()
                .filter_map(|(window, topic)| {
                    topic
                        .as_ref()
                        .filter(|id| !valid.contains(*id))
                        .map(|_| *window)
                })
                .collect()
        };
        for window in stranded {
            self.open_topic_for(window, None);
        }
        let shows_cards = self
            .hub
            .shown_map()
            .iter()
            .any(|(topic, shown)| in_main.contains(topic) && in_main::any(&shown.lines));
        if shows_cards {
            self.hub.show_again(None, true);
        }
    }

    /// Switches `window` to `topic` (`None` for the default conversation).
    pub fn open_topic_for(&self, window: u64, topic: Option<String>) {
        if let Some(switcher) = self
            .hub
            .switchers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&window)
        {
            let _ = switcher.send(topic);
        }
    }

    /// Brings every window here to `at` once. With a window connected it is sent to them now.
    /// With none, the first window that connects within a short while takes it once it is
    /// caught up, so a window that comes later, or the same one again, is not moved. It is not
    /// kept in the conversation and no other PC hears it.
    pub fn reveal(&self, at: Spot, topic: Option<String>) {
        let Ok(line) = serde_json::to_string(&ToWindow::Reveal { at, topic }) else {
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

    /// Which topics dotori is at work in, as windows are told it, from now on. The main session's
    /// PC passes this to the other PCs.
    pub fn working_changes(&self) -> watch::Receiver<BTreeMap<Option<String>, bool>> {
        self.hub.working.subscribe()
    }

    /// Whether dotori is at work now in `topic`, as windows are told it.
    pub fn is_working(&self, topic: Option<&str>) -> bool {
        self.hub
            .working
            .borrow()
            .get(&topic.map(str::to_owned))
            .copied()
            .unwrap_or(false)
    }

    /// Takes whether dotori is at work in `topic` from the PC `pc`. It shows while that PC
    /// answers the owner, whichever of the two this PC learns first.
    pub fn working_elsewhere(&self, pc: &str, topic: Option<String>, busy: bool) {
        self.hub
            .tell_working(Answerer::Pc(pc.to_owned()), topic, busy);
    }

    /// Says which PC answers the owner now. The windows are shown what that PC told, and no
    /// work while none answers. What a PC told is forgotten once another answers after it.
    pub fn answerer_changed(&self, answerer: Answerer) {
        let mut work = self.hub.work();
        if answerer != Answerer::Nobody && answerer != work.last {
            let left = std::mem::replace(&mut work.last, answerer.clone());
            work.told.retain(|(by, _), _| *by != left);
        }
        work.answerer = answerer;
        self.hub.show_working(&work);
    }

    /// Tells every window which PC holds the browser now.
    pub fn browser_at(&self, pc: String, here: bool) {
        if let Ok(line) = serde_json::to_string(&ToWindow::BrowserAt { pc, here }) {
            self.hub.browser.send_replace(Some(line));
        }
    }

    /// Tells every window, now and as each joins, what the assistant is called and how it looks.
    pub fn persona(&self, persona: Persona) {
        if let Ok(line) = serde_json::to_string(&ToWindow::Persona { persona }) {
            self.hub.persona.send_if_modified(|kept| {
                let changed = kept.as_ref() != Some(&line);
                if changed {
                    *kept = Some(line);
                }
                changed
            });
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

    /// Lets windows on other devices, such as phones, watch the browser's screen behind `door`
    /// through their lines. Give it before the channel runs.
    pub fn screen_door(&self, door: ScreenDoor) {
        *self
            .hub
            .screen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(door);
    }

    /// Lets windows on other devices, such as phones, see and change what this PC keeps, as
    /// `keeping` reads and changes it. Give it before the channel runs.
    pub fn keeping(&self, keeping: Arc<dyn Keeping>) {
        *self
            .hub
            .keeping
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(keeping);
    }

    /// Lets windows on this PC open the files of the conversation that are on another PC, as
    /// `seeking` finds them.
    pub fn seeking(&self, seeking: Arc<dyn Seeking>) {
        let _ = self.hub.seeking.set(seeking);
    }

    /// Shapes every line this PC's windows are shown, live or earlier, as `shown` says, and
    /// leaves out the lines it turns into nothing. Every window, a phone too, then sees the
    /// same conversation. Give it before the channel runs.
    pub fn shape(&self, shown: fn(ToWindow) -> Option<ToWindow>) {
        *self
            .hub
            .shape
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = shown;
    }

    /// This daemon's run, which numbers its lines. A restarted daemon numbers them anew.
    pub fn run_id(&self) -> &str {
        &self.run
    }

    /// Shows every window viewing `topic` a job dotori handed to a sub-session, where it sits in
    /// the conversation.
    pub fn job(&self, topic: Option<&str>, id: String, title: String, brief: String) {
        self.hub.jobs.send_if_modified(|jobs| {
            if jobs.get(&id).is_some_and(|known| known.ended.is_some()) {
                jobs.remove(&id);
                true
            } else {
                false
            }
        });
        self.hub.publish(
            topic.map(str::to_owned),
            &ToWindow::Job {
                id,
                title,
                brief,
                at: now_ms(),
                ended: None,
                ran: None,
            },
        );
    }

    /// Tells every window, now and as each joins, how the job `now.id` goes. News that comes
    /// after the job ended, or that knows fewer steps than what was told while the job still runs, is passed over, since
    /// news from a runner and from other PCs can arrive out of order. Only the last jobs are
    /// kept, those that ended going first.
    pub fn job_now(&self, now: JobNow) {
        self.hub.jobs.send_if_modified(|jobs| {
            if jobs.get(&now.id).is_some_and(|known| {
                now.started < known.started
                    || (now.started == known.started
                        && (known.ended.is_some()
                            || (now.ended.is_none() && known.count > now.count)
                            || *known == now))
            }) {
                return false;
            }
            jobs.insert(now.id.clone(), now);
            while jobs.len() > JOBS {
                let oldest = jobs
                    .values()
                    .min_by_key(|job| (job.ended.is_none(), job.started))
                    .map(|job| job.id.clone());
                if let Some(oldest) = oldest {
                    jobs.remove(&oldest);
                }
            }
            true
        });
    }

    /// How each job this PC knows of goes now.
    pub fn jobs_now(&self) -> Vec<JobNow> {
        self.hub.jobs.borrow().values().cloned().collect()
    }

    /// Shows every window viewing `topic` a call dotori wants the owner to allow first, with the
    /// card worded for windows that do not word it themselves.
    pub fn ask(&self, topic: Option<&str>, id: u64, tool: String, input: String, face: AskFace) {
        self.hub.publish(
            topic.map(str::to_owned),
            &ToWindow::Ask {
                id,
                tool,
                input,
                at: now_ms(),
                face: Some(face),
            },
        );
    }

    /// Shows every window viewing `topic` what the owner decided about the call `id`.
    pub fn decided(&self, topic: Option<&str>, id: u64, ok: bool) {
        self.hub
            .publish(topic.map(str::to_owned), &ToWindow::Decided { id, ok });
    }

    /// Shows every window viewing `topic` what came of the call `id`, in the words the main
    /// session hears, with the card's foot worded for windows that do not word it themselves.
    pub fn ran(&self, topic: Option<&str>, id: u64, text: String, face: RanFace) {
        self.hub.publish(
            topic.map(str::to_owned),
            &ToWindow::Ran {
                id,
                text,
                face: Some(face),
            },
        );
    }

    /// Shows every window viewing `topic` that the call `id` no longer waits for the owner. With
    /// no `topic`, the one that shows the card is told, if any does.
    pub fn lapsed(&self, topic: Option<&str>, id: u64) {
        let topic = topic
            .map(str::to_owned)
            .or_else(|| self.hub.card(id).and_then(|(topic, _)| topic));
        self.hub.publish(topic, &ToWindow::Lapsed { id });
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

    /// Where each phone wants its notifications pushed, as phones say it, from now on. Only the
    /// last caller hears.
    pub fn seats(&self) -> mpsc::UnboundedReceiver<Seated> {
        let (seats, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .seats
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(seats);
        heard
    }

    /// The phones, by public key in hex, that are connected now and stay connected while in the
    /// background, so a notice line reaches them without a push.
    pub fn staying(&self) -> watch::Receiver<HashSet<String>> {
        self.hub.staying.subscribe()
    }

    /// Sends `line` to every phone connected now that said how it hears notifications. It is
    /// not kept in the conversation and no window on a PC hears it.
    pub fn tell_phones(&self, line: &ToWindow) {
        let Ok(line) = serde_json::to_string(line) else {
            return;
        };
        for phone in self.hub.phones().values() {
            let _ = phone.lines.send(line.clone());
        }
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
    /// on, with the topic to retry. Only the last caller hears.
    pub fn retries(&self) -> mpsc::UnboundedReceiver<Option<String>> {
        let (retries, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .retries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(retries);
        heard
    }

    /// The job ids the owner asked to stop from a job card in the windows here, from now on. Only
    /// the last caller hears.
    pub fn job_stops(&self) -> mpsc::UnboundedReceiver<String> {
        let (job_stops, heard) = mpsc::unbounded_channel();
        *self
            .hub
            .job_stops
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(job_stops);
        heard
    }

    /// Tells every connected window that a stop request for job `id` could not be delivered.
    pub fn job_stop_failed(&self, id: String) {
        let _ = self.hub.job_stop_failed.send(id);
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

    /// Shows every window viewing `topic` a form card that asks the owner to type something
    /// dotori keeps, with the card worded for windows that do not word it themselves.
    pub fn form(&self, topic: Option<&str>, id: u64, form: Form, face: FormFace) {
        self.hub.publish(
            topic.map(str::to_owned),
            &ToWindow::Form {
                id,
                form,
                at: now_ms(),
                face: Some(face),
            },
        );
    }

    /// Shows every window viewing `topic` that the form card `id` no longer waits, how it ended,
    /// and how it reads now for windows that do not word it themselves.
    pub fn form_closed(&self, topic: Option<&str>, id: u64, closed: Closed, said: String) {
        self.hub.publish(
            topic.map(str::to_owned),
            &ToWindow::FormClosed {
                id,
                closed,
                said: Some(said),
            },
        );
    }

    /// Whether a card for the call `id` shows here and still waits.
    pub fn shows_card(&self, id: u64) -> bool {
        matches!(self.hub.card(id), Some((_, ToWindow::Ask { .. })))
    }

    /// The topic that shows the form card `id` while it waits for the owner, and what it asks.
    pub fn waiting_form(&self, id: u64) -> Option<(Option<String>, Form)> {
        match self.hub.card(id)? {
            (topic, ToWindow::Form { form, .. }) => Some((topic, form)),
            _ => None,
        }
    }

    /// Takes the owner's ask to try again somewhere other than a window here, such as a chat
    /// room's card, as if they asked in a window.
    pub fn retry(&self, topic: Option<String>) {
        self.hub.retry(topic);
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
        let seq = {
            let shown = self.hub.shown_map();
            let mut rooms = self.hub.rooms();
            rooms.insert((channel, place), line.clone());
            if rooms.len() > BACKLOG {
                let mut active = HashSet::new();
                for topic_shown in shown.values() {
                    active.extend(places(&topic_shown.lines));
                }
                rooms.retain(|place, _| active.contains(place));
            }
            shown.get(&None).map_or(0, |default| default.seq)
        };
        let _ = self.hub.live.send(Published {
            line,
            origin: None,
            seq,
            said: None,
            topic: None,
            in_main: Vec::new(),
        });
    }

    /// Names this PC as the one the owner types on in the windows here. What they say on a
    /// window of another device, such as a phone, names no PC. Give it before the channel runs.
    pub fn on_pc(&self, name: String) {
        *self
            .hub
            .here
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(name);
    }

    /// What the owner said in a window on another PC, ready to hand to the agent. `id` is the
    /// message's own, or a new one for a message from a PC that tells none, `at` is when the
    /// owner said it, `pc` is the PC they typed it on, and `topic` is the topic it belongs to.
    pub fn incoming(
        &self,
        id: Option<String>,
        content: Content,
        at: Option<SystemTime>,
        pc: Option<String>,
        topic: Option<String>,
    ) -> Incoming {
        self.hub.incoming(id, content, at, pc, topic)
    }

    /// When the owner's message `id` came to this PC, by this PC's clock, or `None` for one that
    /// came before a start or long ago.
    pub fn arrived_ms(&self, id: &str) -> Option<i64> {
        let named = self.hub.named();
        let (_, at) = named.arrived.iter().find(|(known, _)| known == id)?;
        Some(*at)
    }

    /// Shows what the owner said in a window on the PC `origin` as if said in a window here,
    /// unless the windows here already show that message.
    pub fn show_said(&self, incoming: &Incoming, origin: String) {
        let id = incoming.id.as_str();
        {
            let mut named = self.hub.named();
            if named.shown.iter().any(|shown| shown == id) {
                return;
            }
            named.take(id.to_owned());
        }
        self.hub.publish_said(incoming, Some(origin));
    }

    /// Notes that the windows on every PC show the owner's message `id`, so a phone that sends
    /// it again to this PC is told it was taken.
    pub fn shown_elsewhere(&self, id: String) {
        self.hub.named().take(id);
    }

    /// Notes that the windows here show the owner's message `id`, by a line of the PC that
    /// answers, so no other line of it is added.
    pub fn shown_here(&self, id: String) {
        self.hub.named().show(id);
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

    fn retry(&self, topic: Option<String>) {
        if let Some(retries) = self
            .retries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = retries.send(topic);
        }
    }

    fn stop_job(&self, id: String) {
        if let Some(job_stops) = self
            .job_stops
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = job_stops.send(id);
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

    fn topic_action(&self, action: TopicAction) {
        if let Some(actions) = self
            .topic_actions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = actions.send(action);
        }
    }

    fn publish(&self, topic: Option<String>, event: &ToWindow) {
        let Some(event) = self.shaped(event.clone()) else {
            return;
        };
        let Ok(line) = serde_json::to_string(&event) else {
            return;
        };
        self.note_event(&topic, &event, true);
        self.publish_line(topic, line, None, None);
    }

    fn publish_said(&self, incoming: &Incoming, origin: Option<String>) {
        self.named().arrive(incoming.id.as_str());
        let event = owner_line(&incoming.content);
        if let Ok(line) = serde_json::to_string(&event) {
            self.named().show(incoming.id.as_str().to_owned());
            self.note_event(&incoming.topic, &event, false);
            self.publish_line(
                incoming.topic.clone(),
                line,
                origin,
                Some(incoming.id.as_str().to_owned()),
            );
        }
    }

    fn note_event(&self, topic: &Option<String>, event: &ToWindow, may_unread: bool) {
        let preview = preview_of(event);
        let shows_words_before = topic.is_some() && self.shows_words_before(topic, event);
        let wants_unread =
            may_unread && marks_unread(event) && !(topic.is_none() && in_main::retells(event));
        if preview.is_none() && !wants_unread {
            return;
        }
        let mut state = self.topics_state();
        let mark_unread = wants_unread && !self.sees(topic, event);
        let mut changed = false;
        if let Some((text, at)) = preview {
            let replace = state.last.get(topic).is_none_or(|(prev_text, prev_at)| {
                at > *prev_at || (at == *prev_at && text != *prev_text)
            });
            if replace {
                state.last.insert(topic.clone(), (text, at));
                changed = true;
            }
        }
        if shows_words_before {
            changed |= state.unread.shown_in_main(topic.as_deref());
        }
        if mark_unread {
            changed |= state
                .unread
                .add(topic.as_deref(), topic.is_some() && in_main::shows(event));
        }
        if changed {
            self.broadcast_topics(&state);
        }
    }

    fn shows_words_before(&self, topic: &Option<String>, event: &ToWindow) -> bool {
        self.shown_map()
            .get(topic)
            .and_then(|shown| shown.lines.back())
            .and_then(|line| serde_json::from_str::<ToWindow>(line).ok())
            .is_some_and(|before| in_main::brings(&before, event))
    }

    fn broadcast_topics(&self, state: &TopicsState) {
        if !state.initialized {
            return;
        }
        let last_of = |meta: &TopicMeta| state.last.get(&Some(meta.id.clone()));
        let mut known: Vec<&TopicMeta> = state.known.iter().collect();
        known.sort_by_cached_key(|meta| {
            let spoke_at = last_of(meta).map_or(meta.created_ms, |(_, at)| *at);
            (meta.place, Reverse(spoke_at), meta.id.clone())
        });
        let list = known
            .into_iter()
            .map(|meta| {
                let last = last_of(meta);
                TopicInfo {
                    id: meta.id.clone(),
                    name: meta.name.clone(),
                    preview: last.map(|(text, _)| text.clone()),
                    last_at: last.map(|(_, at)| *at),
                    unread: state.unread.dots(Some(&meta.id)),
                    instructions: meta.instructions.clone(),
                }
            })
            .collect();
        let event = ToWindow::Topics {
            list,
            default_unread: state.unread.dots(None),
            arranges: true,
            instructs: true,
            default_instructions: state.default_instructions.clone(),
        };
        if let Ok(line) = serde_json::to_string(&event) {
            self.topics_line.send_if_modified(|kept| {
                let changed = kept.as_ref() != Some(&line);
                if changed {
                    *kept = Some(line);
                }
                changed
            });
        }
    }

    fn topics_state(&self) -> std::sync::MutexGuard<'_, TopicsState> {
        self.topics_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn window_topics(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Option<String>>> {
        self.window_topics
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn work(&self) -> std::sync::MutexGuard<'_, Work> {
        self.work
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn tell_working(&self, by: Answerer, topic: Option<String>, busy: bool) {
        let mut work = self.work();
        if busy {
            work.told.insert((by, topic), true);
        } else {
            work.told.remove(&(by, topic));
        }
        self.show_working(&work);
    }

    fn show_working(&self, work: &Work) {
        let mut active = BTreeMap::new();
        for ((by, topic), busy) in &work.told {
            if *by == work.answerer && *busy {
                active.insert(topic.clone(), true);
            }
        }
        self.working.send_if_modified(|shown| {
            let changed = *shown != active;
            *shown = active;
            changed
        });
    }

    fn here(&self) -> Option<String> {
        self.here
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn incoming(
        &self,
        id: Option<String>,
        content: Content,
        at: Option<SystemTime>,
        pc: Option<String>,
        topic: Option<String>,
    ) -> Incoming {
        Incoming {
            id: id.map_or_else(message_id, ExternalMessageId::new),
            place: place_of_topic(topic.as_deref()),
            sender_id: ExternalUserId::new(OWNER),
            sender_name: String::from(OWNER),
            content,
            audience: Audience::Owner,
            at,
            pc,
            topic,
        }
    }

    fn is_watched_topic(&self, topic: &Option<String>) -> bool {
        self.watching
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .any(|watched_topic| watched_topic == topic)
    }

    fn sees(&self, topic: &Option<String>, line: &ToWindow) -> bool {
        self.is_watched_topic(topic) || (in_main::shows(line) && self.is_watched_topic(&None))
    }

    fn watch(&self, window: u64, watched: bool, topic: Option<String>) {
        {
            let mut watching = self
                .watching
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if watched {
                watching.insert(window, topic.clone());
            } else {
                watching.remove(&window);
            }
            self.watched.send_replace(!watching.is_empty());
        }
        if watched {
            let mut state = self.topics_state();
            if state.unread.seen(topic.as_deref()) {
                self.broadcast_topics(&state);
            }
        }
    }

    fn set_window_topic_checked(&self, window: u64, requested: Option<String>) -> Option<String> {
        let state = self.topics_state();
        let effective = match requested {
            Some(id) if !state.initialized || state.known.iter().any(|meta| meta.id == id) => {
                Some(id)
            }
            _ => None,
        };
        self.window_topics().insert(window, effective.clone());
        effective
    }

    fn register_switcher(&self, window: u64, tx: mpsc::UnboundedSender<Option<String>>) {
        self.switchers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(window, tx);
        self.window_topics().insert(window, None);
    }

    fn shown_map(&self) -> std::sync::MutexGuard<'_, HashMap<Option<String>, Shown>> {
        self.shown
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn rooms(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), String>> {
        self.rooms
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn shaped(&self, event: ToWindow) -> Option<ToWindow> {
        let shown = *self
            .shape
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        shown(event)
    }

    fn publish_line(
        &self,
        topic: Option<String>,
        line: String,
        origin: Option<String>,
        said: Option<String>,
    ) {
        let answering = self.answering.load(std::sync::atomic::Ordering::Relaxed);
        let mut map = self.shown_map();
        let held = map.entry(topic.clone()).or_default();
        if answering || said.is_some() {
            if held.apart.len() == BACKLOG {
                held.apart.pop_front();
            }
            held.apart.push_back(OwnLine {
                line: line.clone(),
                said: said.clone(),
            });
        }
        self.publish_held(topic, held, line, origin, said);
    }

    fn publish_held(
        &self,
        topic: Option<String>,
        shown: &mut Shown,
        line: String,
        origin: Option<String>,
        said: Option<String>,
    ) {
        let in_main = self.in_main(topic.as_ref(), shown.lines.back(), &line);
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
            said,
            topic,
            in_main,
        });
    }

    fn in_main(&self, topic: Option<&String>, before: Option<&String>, line: &str) -> Vec<String> {
        let Some(topic) = topic else {
            return Vec::new();
        };
        let state = self.topics_state();
        let Some(topic) = state.known.iter().find(|known| known.id == *topic) else {
            return Vec::new();
        };
        let Ok(event) = serde_json::from_str::<ToWindow>(line) else {
            return Vec::new();
        };
        let before = before.and_then(|line| serde_json::from_str::<ToWindow>(line).ok());
        in_main::lines(topic, before.as_ref(), &event)
            .iter()
            .filter_map(|line| serde_json::to_string(line).ok())
            .collect()
    }

    fn card(&self, id: u64) -> Option<(Option<String>, ToWindow)> {
        self.shown_map().iter().find_map(|(topic, shown)| {
            let mut card = None;
            for event in shown
                .lines
                .iter()
                .filter_map(|line| serde_json::from_str::<ToWindow>(line).ok())
            {
                match &event {
                    ToWindow::Ask { id: shown, .. } | ToWindow::Form { id: shown, .. }
                        if *shown == id =>
                    {
                        card = Some(event);
                    }
                    ToWindow::Decided { id: over, .. }
                    | ToWindow::Lapsed { id: over }
                    | ToWindow::FormClosed { id: over, .. }
                        if *over == id =>
                    {
                        card = None;
                    }
                    _ => {}
                }
            }
            Some((topic.clone(), card?))
        })
    }

    fn show_again(&self, topic: Option<String>, in_main: bool) {
        self.again.send_modify(|again| {
            if topic.is_some() && in_main {
                *again.entry(None).or_insert(0) += 1;
            }
            *again.entry(topic).or_insert(0) += 1;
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
        topic: &Option<String>,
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
        let map = self.shown_map();
        let rooms = self.rooms();
        let mut first = Vec::new();
        if topic.is_none() {
            first.extend(rooms.values().cloned());
        }
        if topic.is_none() {
            let state = self.topics_state();
            let none = VecDeque::new();
            first.extend(in_main::among(
                map.get(&None).map_or(&none, |shown| &shown.lines),
                state
                    .known
                    .iter()
                    .filter_map(|known| Some((known, &map.get(&Some(known.id.clone()))?.lines))),
            ));
        } else if let Some(shown) = map.get(topic) {
            first.extend(shown.lines.iter().cloned());
        }
        (first, self.live.subscribe(), revealed)
    }

    fn leave(&self, window: u64) {
        self.reveals().windows.remove(&window);
        self.switchers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&window);
        self.window_topics().remove(&window);
        let mut phones = self.phones();
        phones.remove(&window);
        self.staying_changed(&phones);
    }

    fn staying_changed(&self, phones: &HashMap<u64, Phone>) {
        let now: HashSet<String> = phones
            .values()
            .filter(|phone| phone.stays)
            .map(|phone| phone.id.clone())
            .collect();
        self.staying.send_if_modified(|staying| {
            let changed = *staying != now;
            *staying = now;
            changed
        });
    }

    fn named(&self) -> std::sync::MutexGuard<'_, Named> {
        self.named
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn phones(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Phone>> {
        self.phones
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn notices(
        &self,
        window: u64,
        phone: String,
        stays: bool,
        push: Option<Seat>,
        lines: mpsc::UnboundedSender<String>,
    ) {
        let mut phones = self.phones();
        phones.insert(
            window,
            Phone {
                id: phone.clone(),
                stays,
                lines,
            },
        );
        self.staying_changed(&phones);
        drop(phones);
        if let Some(seats) = self
            .seats
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = seats.send(Seated { phone, push });
        }
    }
}

fn message_id() -> ExternalMessageId {
    ExternalMessageId::new(uuid::Uuid::now_v7().to_string())
}

impl Channel for AppChannel {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        let doorway = self
            .doorway
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        Box::pin(async move {
            let Some(doorway) = doorway else {
                return Err(ChannelError {
                    detail: String::from("the app channel is already running"),
                });
            };
            let mut proven = doorway.admit().map_err(failed)?;
            let mut away = self
                .windows
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
            let mut windows = JoinSet::new();
            let mut phones = JoinSet::new();
            loop {
                let accepted = tokio::select! {
                    accepted = proven.next() => accepted,
                    window = next_away(&mut away) => {
                        while phones.try_join_next().is_some() {}
                        if phones.len() < PHONES {
                            phones.spawn(serve_window(
                                window,
                                self.still,
                                Arc::clone(&self.hub),
                                Arc::clone(&inbox),
                            ));
                        }
                        continue;
                    }
                };
                let Some(stream) = accepted else {
                    return Ok(());
                };
                while windows.try_join_next().is_some() {}
                if windows.len() >= WINDOWS {
                    drop(stream);
                    continue;
                }
                windows.spawn(serve(
                    stream,
                    Gate {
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

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.reply(&place, &content, false);
        Box::pin(async { Ok(()) })
    }

    fn deliver_before_card(
        &self,
        place: Place,
        content: Content,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.reply(&place, &content, true);
        Box::pin(async { Ok(()) })
    }
}

impl AppChannel {
    fn reply(&self, place: &Place, content: &Content, before_card: bool) {
        self.hub.publish(
            topic_of_place(place),
            &ToWindow::Reply {
                text: content.as_str().to_owned(),
                files: content.paths(),
                at: now_ms(),
                before_card,
            },
        );
    }
}

impl AppWindow for AppChannel {
    fn working(&self, topic: Option<&str>, busy: bool) {
        self.hub
            .tell_working(Answerer::Here, topic.map(str::to_owned), busy);
    }

    fn failed(&self, topic: Option<&str>, failure: Failure, detail: String, _: Option<Origin>) {
        self.hub.publish(
            topic.map(str::to_owned),
            &ToWindow::ModelFailed {
                failure,
                detail,
                at: now_ms(),
            },
        );
    }

    fn retried(&self, topic: Option<&str>) {
        self.hub
            .publish(topic.map(str::to_owned), &ToWindow::Retried);
    }

    fn show(&self, traffic: Traffic) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.hub.publish(
            traffic.topic,
            &ToWindow::Traffic {
                channel: traffic.address.channel.as_str().to_owned(),
                place: traffic.address.place.as_str().to_owned(),
                who: traffic.who,
                text: traffic.text,
                files: traffic.files,
                at: now_ms(),
                before_card: traffic.before_card,
            },
        );
        Box::pin(async { Ok(()) })
    }
}

fn marks_unread(event: &ToWindow) -> bool {
    match event {
        ToWindow::Reply { .. }
        | ToWindow::Ask { .. }
        | ToWindow::Form { .. }
        | ToWindow::ModelFailed { .. } => true,
        ToWindow::Traffic {
            channel,
            place,
            who,
            ..
        } if channel == super::TOPIC => {
            who == "dotori" && (place.starts_with(super::ANSWERED) || in_main::answers(event))
        }
        ToWindow::Traffic { .. } => true,
        _ => false,
    }
}

fn preview_of(event: &ToWindow) -> Option<(String, i64)> {
    let (text, at) = match event {
        ToWindow::Reply { text, at, .. } | ToWindow::Owner { text, at, .. } => (text.as_str(), *at),
        ToWindow::Traffic {
            channel,
            place,
            who,
            ..
        } if channel == super::TOPIC && place.starts_with(super::ANSWERED) && who != "dotori" => {
            return None;
        }
        ToWindow::Traffic { text, at, .. } => (text.as_str(), *at),
        _ => return None,
    };
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let preview: String = line.chars().take(PREVIEW_CHARS).collect();
    Some((preview, at))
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
        files: content.paths(),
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

mod backlog;
mod in_main;
mod kept;
mod screen;
mod serving;
mod sought;
mod unread;

pub use kept::AddConnector;
pub use kept::ChangeConnector;
pub use kept::Keeping;
pub use screen::ScreenDoor;
pub use serving::LINE_LONGEST;
pub use sought::FilePiece;
pub use sought::Seeking;
pub use sought::Sought;

#[cfg(test)]
#[path = "app.test.rs"]
mod tests;
