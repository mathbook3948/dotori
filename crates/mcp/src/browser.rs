use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use dotori_core::tool::Told;
use dotori_core::tool::ToolName;
use dotori_secret::Secret;
use reqwest::Url;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::BufReader;
use tokio::process::Child;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio::time;

use crate::Tab;
use crate::Tool;
use crate::ToolFuture;
use crate::auth::Challenge;
use crate::auth::Challenges;
use crate::card;
use crate::card::Account;
use crate::card::Accounts;
use crate::card::Answer;
use crate::card::Carried;
use crate::card::FillSpec;
use crate::card::Hidden;
use crate::card::Keeping;
use crate::card::Kept;
use crate::card::LogInSpec;
use crate::card::Offer;
use crate::card::Role;
use crate::cdp::Cdp;
use crate::chrome;
use crate::fetch;
use crate::installed;
use crate::playwright::Driver;
use crate::playwright::key_events;
use crate::screen::Ask;
use crate::screen::Fit;
use crate::screen::Screen;
use crate::script;
use crate::script::value::Native;
use crate::skills;
use crate::trail;
use crate::trail::Footprint;
use crate::trail::Trail;
use crate::upload::Upload;

const START_WAIT: Duration = Duration::from_secs(20);
const LOAD_WAIT: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_millis(400);
const POLL: Duration = Duration::from_millis(200);
const SNAPSHOT: &str = include_str!("snapshot.js");
const FILL_JS: &str = include_str!("fill.js");
const UPLOAD_JS: &str = include_str!("upload.js");
const SHOWN: usize = 20_000;
const CLOSE_WAIT: Duration = Duration::from_secs(10);
const RUN_WAIT: Duration = Duration::from_secs(100);
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const WORLD: &str = "dotori";
const PIPED: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#;
const ASKS_PASSWORD: &str = "({ href: location.href, asks: Array.from(document.querySelectorAll('input[type=password]')).some((el) => { const style = getComputedStyle(el); const rect = el.getBoundingClientRect(); return style.display !== 'none' && style.visibility !== 'hidden' && rect.width > 0 && rect.height > 0; }) })";

/// The tool that runs Playwright-style code in dotori's browser.
pub const RUN: &str = "run_in_browser";
/// The tool that reads the page open in dotori's browser.
pub const READ: &str = "read_page";
/// The tool that asks the owner to take the browser over.
pub const ASK: &str = "ask_owner_in_browser";
/// The tool that shows the owner a card to fill the page's fields.
pub const FILL: &str = "ask_owner_to_fill";
/// The tool that logs in with an account the vault keeps.
pub const FILL_LOGIN: &str = "fill_login";
/// The tool that puts files of the PC that holds the browser into the page, once the owner
/// allowed it.
pub const UPLOAD: &str = "upload_files";
/// Every browser tool, which run on the PC that holds the browser.
pub const TOOLS: [&str; 6] = [RUN, READ, ASK, FILL, FILL_LOGIN, UPLOAD];
/// The browser tools that reach the owner in the chat window. Each waits for the owner there: for
/// a card's answer, or for the browser handed back.
pub const OWNER_TOOLS: [&str; 3] = [ASK, FILL, FILL_LOGIN];
/// The browser tools only the main session has: those that reach the owner, and the upload, which
/// runs only once the owner allowed the call.
pub const MAIN_TOOLS: [&str; 4] = [ASK, FILL, FILL_LOGIN, UPLOAD];
/// How long a call to `tool` may wait for the owner in the chat window: for a card's answer, or
/// for the browser handed back.
pub fn owner_wait(tool: &str) -> Duration {
    match tool {
        ASK => ASK_WAIT,
        FILL | FILL_LOGIN => CARD_WAIT,
        _ => Duration::ZERO,
    }
}

const CARD_WAIT: Duration = Duration::from_secs(240);
const ASK_WAIT: Duration = Duration::from_secs(30 * 60);
const AUTH_WAIT: Duration = Duration::from_secs(90);
const PRESS_PAUSE: Duration = Duration::from_millis(150);
const SEAL_WAIT: Duration = Duration::from_secs(2);
const PENDING_WAIT: Duration = Duration::from_secs(10 * 60);
const CHOOSER_WAIT: Duration = Duration::from_secs(5);
const ANY_DROP: u64 = 1 | 2 | 16;
const NO_CHOOSER: &str = "the page has no file chooser open, so dotori put no file in. Name the \
                          file input, the button that opens the file chooser, or the drop area with `ref`";
const CHANGED: &str = "the page changed since the card was shown, so dotori stopped; read the page \
                       and show the owner a new card";
const OTHER_WINDOW: &str = "another window of the browser opened since the card was shown, so \
                            dotori typed nothing; read the page and show the owner the card again";
const IN_ADDRESS: &str = "the page tried to open an address holding the password or code, so dotori \
                          stopped it in the browser before it was sent and cleared what it typed. \
                          This site's form cannot be filled by a card or fill_login; tell the owner \
                          that it would send the password in the address, so dotori does not log \
                          in there.";
const ASKED_AGAIN: &str = "You asked the owner again, so this ask ended; the newer one tells you \
                           when they hand the browser back.";
const NO_WINDOW: &str = "No dotori chat window is open on any of the owner's PCs, so the owner \
                         cannot see a card. Ask the owner to open the dotori window on one of their PCs \
                         and to ask you again; while none is open no card shows on Telegram, Slack or \
                         Discord either.";
const LOGINS_EVERY: Duration = Duration::from_secs(60);
const TAB_IDLE: Duration = Duration::from_secs(10 * 60);
const MOST_TABS: usize = 6;

fn touched() -> String {
    Told::happened("code ran on this page since it loaded, so dotori shows no card and fills nothing on it")
        .next("Load it again with read_page and its `url`, then call this again without running evaluate on it first.")
        .text()
}

fn still_sealed() -> String {
    Told::happened("dotori typed into this page, so no code runs on it until it loads again")
        .next("read_page with its `url` loads it again.")
        .text()
}

fn sealed() -> String {
    Told::happened(
        "dotori typed the owner's words into this page, so no code runs on it until it loads again",
    )
    .next("page.goto works, and read_page with its `url` loads it again.")
    .text()
}

fn card_waiting() -> String {
    Told::happened("a card waits for the owner in the chat window, so no code runs in the browser until they answer or it closes")
        .next("read_page still works. What comes of the card arrives on the `decision` channel: run this again then if it is still needed.")
        .text()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Owner,
    Nobody,
}

impl Pick {
    fn of(tab: &Tab) -> Self {
        match tab {
            Tab::Main => Self::Owner,
            Tab::Run(_) => Self::Nobody,
        }
    }
}

fn needs_a_pick(origin: &str, trusted: &[&Account]) -> String {
    let why = if trusted.len() > 1 {
        "several kept accounts are marked as trusted"
    } else {
        "no one kept account is marked as trusted for this page"
    };
    Told::happened(format!(
        "{why} on {origin}, so the login in a check filled nothing, and nobody is there to ask while \
         a check runs"
    ))
    .next(
        "Leave fill_login out of the check and have the routine's task call it after the check \
         returns: then the owner picks the account, or marks one as trusted for this page.",
    )
    .text()
}

fn owner_holds() -> String {
    Told::happened("the owner is using the browser now")
        .next("When you asked them to with ask_owner_in_browser, their handing it back arrives on the `decision` channel: go on then.")
        .text()
}

fn handed_back_told() -> String {
    Told::happened("The owner handed the browser back.")
        .next("Read the page to see what they did, then go on with what you were doing.")
        .text()
}

fn windows_closed_told() -> String {
    Told::happened(
        "The owner closed every dotori window while they held the browser, so it came back; \
         they may not be done.",
    )
    .next("Read the page, and ask them in the chat if it is unclear.")
    .text()
}

fn closed_before_taken_told() -> String {
    Told::happened(
        "The owner closed the browser window before the browser was theirs, so nothing was done \
         there.",
    )
    .next("Read the page, and ask them in the chat if it is unclear.")
    .text()
}

fn put_off_told() -> String {
    Told::happened("The owner put this off without taking the browser, so nothing was done there.")
        .next("Do not ask them again until they ask you to; go on with what they say in the chat.")
        .text()
}

/// The browser dotori drives when no path is set: a Chrome or Edge on this computer, and then the
/// Chrome for Testing already in `downloads`.
pub fn automatic(downloads: &Path) -> Option<PathBuf> {
    detect(downloads).map(|chosen| chosen.executable)
}

fn detect(downloads: &Path) -> Option<Chosen> {
    prefer(installed::found(), chrome::installed(downloads))
}

fn prefer(installed: Option<Chosen>, downloaded: Option<PathBuf>) -> Option<Chosen> {
    installed.or_else(|| {
        downloaded.map(|executable| Chosen {
            executable,
            kind: Kind::Testing,
        })
    })
}

fn start(config: &BrowserConfig) -> Option<Chosen> {
    config
        .executable
        .clone()
        .filter(|path| path.is_file())
        .map(|executable| Chosen {
            executable,
            kind: Kind::Custom,
        })
        .or_else(|| detect(&config.downloads))
}

fn profile_for(base: &Path, kind: Kind) -> PathBuf {
    base.join(match kind {
        Kind::Testing => "testing",
        Kind::Chrome => "chrome",
        Kind::Edge => "edge",
        Kind::Custom => "custom",
    })
}

/// How the browser runs. A profile folder keeps logins between runs, and each kind of browser gets
/// a folder of its own in `profiles`, since one browser may refuse or reset a profile that another
/// build wrote. Without
/// an executable that is a file, a Chrome or Edge already on this computer is used, and then
/// dotori's own Chrome for Testing in `downloads`, fetched there on first use. The browser has no
/// window of its own: the owner sees it on the chat window's screen.
#[derive(Clone, Debug)]
pub struct BrowserConfig {
    pub executable: Option<PathBuf>,
    pub downloads: PathBuf,
    pub profiles: PathBuf,
    /// Variables the browser does not inherit from dotori, such as every secret.
    pub hidden_env: Vec<String>,
    /// Where the browser's logins go out to the owner's other PCs, and where theirs come in.
    pub logins: Option<Arc<dyn Logins>>,
    /// Where the accounts the owner linked are kept.
    pub accounts: Option<Arc<dyn Accounts>>,
    /// The skills folder, whose skill for a site is named in front of what a page shows.
    pub skills: Option<PathBuf>,
    /// Where each call, and the owner's taking over the browser, leaves a footprint.
    pub trail: Option<Arc<dyn Trail>>,
}

/// Where the browser's cookies are kept for the owner's other PCs: this browser's own copy, which
/// goes out to them, and the newest copy another PC's browser had, which comes in. Only the user
/// can read them.
pub trait Logins: Send + Sync + std::fmt::Debug {
    /// The copy this browser last kept.
    fn ours(&self) -> Option<LoginCopy>;

    /// Keeps `copy` as this browser's own.
    fn keep_ours(&self, copy: &LoginCopy) -> Result<(), String>;

    /// Another PC's copy, when it is newer than this browser's own and than any taken in before.
    fn newer(&self) -> Option<LoginCopy>;

    /// Marks the copy made at `at` taken in, so it is not taken again.
    fn taken(&self, at: i64) -> Result<(), String>;
}

/// A copy of a browser's cookies and when it was made, in milliseconds since the Unix epoch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LoginCopy {
    pub at: i64,
    pub cookies: Secret<Vec<Value>>,
}

/// One browser shared by every browser tool. It starts on first use and starts again if it died.
pub struct Browser {
    config: BrowserConfig,
    install: Arc<std::sync::Mutex<Install>>,
    running: Mutex<Option<Arc<Running>>>,
    screen: Arc<Screen>,
    shown: Arc<std::sync::Mutex<Option<Shown>>>,
    owner: Mutex<Option<(Arc<OpenTab>, tokio::sync::OwnedMutexGuard<()>)>>,
    held: watch::Sender<Option<Tab>>,
    showing: Mutex<()>,
    asking: AtomicU64,
    working: std::sync::Mutex<usize>,
    logins: SharedChallenges,
    taking: AtomicBool,
    gave: watch::Sender<u64>,
    handed: watch::Sender<(u64, Back)>,
    asked: watch::Sender<u64>,
    left: watch::Sender<(u64, Left)>,
    locked: std::sync::Mutex<HashSet<String>>,
    card: std::sync::Mutex<Option<Waiting>>,
    next_card: AtomicU64,
    hidden: Arc<std::sync::Mutex<Hidden>>,
    carried: std::sync::Mutex<Option<Carried>>,
    pending: Arc<std::sync::Mutex<Option<Pending>>>,
    news: std::sync::Mutex<Vec<String>>,
    sizes: watch::Sender<Option<Fit>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Back {
    Given,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    Later,
    Closed,
}

struct Waiting {
    id: u64,
    answer: oneshot::Sender<Answer>,
}

enum Waited {
    Answer(Answer),
    Lapsed,
    Replaced,
}

struct Checked {
    origin: String,
    host: String,
    path: String,
    url: String,
    ticked: Vec<(u64, bool)>,
    account: Option<String>,
    loader: String,
    roles: Vec<(u64, Role)>,
    nodes: Vec<(u64, i64)>,
}

struct Pending {
    accounts: Arc<dyn Accounts>,
    account: card::Account,
    origin: String,
    at: Instant,
}

#[derive(Debug, Default)]
struct Looked {
    origin: Option<String>,
    href: String,
    loader: Option<String>,
    asks: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Login {
    Past,
    Asks,
    Left,
    Stays,
}

struct Ran {
    page: String,
    login: Option<Login>,
}

enum Step {
    Type(u64, Secret<String>, bool),
    Set(u64, bool),
    Click(u64),
}

type SharedChallenges = Arc<std::sync::Mutex<Challenges<Arc<Cdp>>>>;

impl std::fmt::Debug for Browser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Browser")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
struct Shown {
    cdp: Arc<Cdp>,
    tab: Arc<OpenTab>,
}

impl Shown {
    fn session(&self) -> String {
        self.tab.session_shown()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Testing,
    Chrome,
    Edge,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chosen {
    pub(crate) executable: PathBuf,
    pub(crate) kind: Kind,
}

#[derive(Debug)]
enum Install {
    Fetching,
    Ready(Chosen),
    Failed(String),
}

pub(crate) struct Running {
    child: Mutex<Child>,
    cdp: Arc<Cdp>,
    watcher: tokio::task::JoinHandle<()>,
    screen: Arc<Screen>,
    tabs: Arc<Tabs>,
    opening: Mutex<()>,
    agent: Option<Value>,
}

/// One page of the browser that a run drives, with the windows it opened.
pub(crate) struct OpenTab {
    tab: Tab,
    target: String,
    session: String,
    frame: String,
    world: Mutex<Option<i64>>,
    marks: std::sync::Mutex<Marks>,
    loader: watch::Sender<Option<String>>,
    acting: Arc<Mutex<()>>,
    popup: std::sync::Mutex<Option<(String, String)>>,
    chooser: std::sync::Mutex<Option<Value>>,
    shown: AtomicBool,
    used: std::sync::Mutex<Instant>,
}

impl OpenTab {
    fn new(tab: Tab, target: String, session: String, frame: String) -> Self {
        Self {
            tab,
            target,
            session,
            frame,
            world: Mutex::new(None),
            marks: std::sync::Mutex::default(),
            loader: watch::Sender::new(None),
            acting: Arc::new(Mutex::new(())),
            popup: std::sync::Mutex::new(None),
            chooser: std::sync::Mutex::new(None),
            shown: AtomicBool::new(false),
            used: std::sync::Mutex::new(Instant::now()),
        }
    }

    fn touch(&self) {
        *self.used.lock().expect("unpoisoned") = Instant::now();
    }

    fn session_shown(&self) -> String {
        self.popup
            .lock()
            .expect("unpoisoned")
            .as_ref()
            .map_or_else(|| self.session.clone(), |(_, session)| session.clone())
    }

    fn current(&self) -> Option<String> {
        self.loader.borrow().clone()
    }

    fn mark_current(&self, mark: impl FnOnce(&mut Marks, String)) {
        if let Some(current) = self.current() {
            mark(&mut self.marks.lock().expect("unpoisoned"), current);
        }
    }

    fn idle(&self) -> bool {
        self.tab != Tab::Main
            && !self.shown.load(Ordering::SeqCst)
            && self.used.lock().expect("unpoisoned").elapsed() > TAB_IDLE
            && self.acting.try_lock().is_ok()
    }
}

#[derive(Default)]
struct Tabs {
    found: std::sync::Mutex<Found>,
    arrived: watch::Sender<HashMap<String, String>>,
}

#[derive(Default)]
struct Found {
    by_tab: HashMap<Tab, Arc<OpenTab>>,
    by_target: HashMap<String, Arc<OpenTab>>,
    by_session: HashMap<String, Arc<OpenTab>>,
}

impl Tabs {
    fn of_session(&self, session: Option<&str>) -> Option<Arc<OpenTab>> {
        let found = self.found.lock().expect("unpoisoned");
        found.by_session.get(session?).cloned()
    }

    fn left(&self, session: &str) {
        self.found
            .lock()
            .expect("unpoisoned")
            .by_session
            .remove(session);
    }

    fn of_target(&self, target: &str) -> Option<Arc<OpenTab>> {
        self.found
            .lock()
            .expect("unpoisoned")
            .by_target
            .get(target)
            .cloned()
    }

    fn of_tab(&self, tab: &Tab) -> Option<Arc<OpenTab>> {
        self.found
            .lock()
            .expect("unpoisoned")
            .by_tab
            .get(tab)
            .cloned()
    }

    fn add(&self, open: &Arc<OpenTab>) {
        let mut found = self.found.lock().expect("unpoisoned");
        found.by_tab.insert(open.tab.clone(), Arc::clone(open));
        found
            .by_target
            .insert(open.target.clone(), Arc::clone(open));
        found
            .by_session
            .insert(open.session.clone(), Arc::clone(open));
    }

    fn join(&self, open: &Arc<OpenTab>, target: &str, session: &str) {
        let mut found = self.found.lock().expect("unpoisoned");
        found.by_target.insert(target.to_owned(), Arc::clone(open));
        found
            .by_session
            .insert(session.to_owned(), Arc::clone(open));
    }

    fn gone(&self, target: &str) -> Option<Arc<OpenTab>> {
        let mut found = self.found.lock().expect("unpoisoned");
        let open = found.by_target.remove(target)?;
        if open.target == target {
            found.by_tab.remove(&open.tab);
            found.by_target.retain(|_, each| !Arc::ptr_eq(each, &open));
            found.by_session.retain(|_, each| !Arc::ptr_eq(each, &open));
        }
        Some(open)
    }

    fn all(&self) -> Vec<Arc<OpenTab>> {
        self.found
            .lock()
            .expect("unpoisoned")
            .by_tab
            .values()
            .cloned()
            .collect()
    }
}

#[derive(Default)]
struct Marks {
    touched: HashSet<String>,
    sealed: HashSet<String>,
    typed: HashMap<String, Vec<i64>>,
    stopped: HashSet<String>,
}

struct Marked {
    touched: bool,
    sealed: bool,
    stopped: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}

impl std::fmt::Debug for Running {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Running").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Run,
    Read,
    Ask,
    Fill,
    LogIn,
    Upload,
}

const ACTIONS: [Action; 6] = [
    Action::Run,
    Action::Read,
    Action::Ask,
    Action::Fill,
    Action::LogIn,
    Action::Upload,
];

impl Action {
    fn owner_only(self) -> bool {
        match self {
            Self::Run | Self::Read => false,
            Self::Ask | Self::Fill | Self::LogIn | Self::Upload => true,
        }
    }
}

/// One of the browser tools, all driving the same browser.
#[derive(Debug)]
pub struct BrowserTool {
    browser: Arc<Browser>,
    action: Action,
}

impl Browser {
    /// Starts fetching dotori's own browser in the background unless it is there or another one
    /// is set, so the first page does not wait for the download. The browser shows itself on
    /// `screen` while a chat window watches.
    pub fn new(config: BrowserConfig) -> Arc<Self> {
        let (screen, asks) = Screen::new();
        Self::with_screen(config, screen, asks)
    }

    pub fn with_screen(
        config: BrowserConfig,
        screen: Arc<Screen>,
        asks: mpsc::UnboundedReceiver<Ask>,
    ) -> Arc<Self> {
        let install = match start(&config) {
            Some(chosen) => Install::Ready(chosen),
            None => Install::Fetching,
        };
        let fetching = matches!(install, Install::Fetching);
        let install = Arc::new(std::sync::Mutex::new(install));
        if fetching {
            fetch(Arc::clone(&install), config.downloads.clone());
        }
        let browser = Arc::new(Self {
            config,
            install,
            running: Mutex::new(None),
            screen,
            shown: Arc::new(std::sync::Mutex::new(None)),
            owner: Mutex::new(None),
            held: watch::Sender::new(None),
            showing: Mutex::new(()),
            asking: AtomicU64::new(0),
            working: std::sync::Mutex::new(0),
            logins: Arc::default(),
            taking: AtomicBool::new(false),
            gave: watch::Sender::new(0),
            handed: watch::Sender::new((0, Back::Given)),
            asked: watch::Sender::new(0),
            left: watch::Sender::new((0, Left::Later)),
            locked: std::sync::Mutex::default(),
            card: std::sync::Mutex::new(None),
            next_card: AtomicU64::new(card_start()),
            hidden: Arc::default(),
            carried: std::sync::Mutex::new(None),
            pending: Arc::default(),
            news: std::sync::Mutex::default(),
            sizes: watch::Sender::new(None),
        });
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::spawn(Arc::clone(&browser).listen(asks));
            tokio::spawn(Arc::clone(&browser).follow_sizes());
        }
        browser
    }

    async fn listen(self: Arc<Self>, mut asks: mpsc::UnboundedReceiver<Ask>) {
        while let Some(ask) = asks.recv().await {
            let done = match ask {
                Ask::Watch(on) => {
                    if !on {
                        self.gave.send_modify(|gave| *gave += 1);
                    }
                    if !on && self.give_back(Back::Closed).await {
                        self.screen.update(json!({ "mode": "idle" }));
                    }
                    self.cast(on).await
                }
                Ask::Take => {
                    if !self.taking.swap(true, Ordering::SeqCst) {
                        let browser = Arc::clone(&self);
                        let since = *self.gave.borrow();
                        tokio::spawn(async move {
                            if let Err(error) = browser.take(since).await {
                                browser.screen.update(json!({ "error": error }));
                            }
                            browser.taking.store(false, Ordering::SeqCst);
                        });
                    }
                    Ok(())
                }
                Ask::Give(ask) => {
                    self.gave.send_modify(|gave| *gave += 1);
                    if !self.give_back(Back::Given).await
                        && let Some(ask) = ask
                    {
                        self.left.send_replace((ask, Left::Closed));
                    }
                    self.screen.update(json!({ "mode": "idle", "error": null }));
                    Ok(())
                }
                Ask::Input(input) if input.get("kind").and_then(Value::as_str) == Some("auth") => {
                    self.auth(&input).await
                }
                Ask::Input(input)
                    if input.get("kind").and_then(Value::as_str) == Some("ask")
                        && input.get("later").and_then(Value::as_bool) == Some(true) =>
                {
                    if let Some(ask) = input.get("id").and_then(Value::as_u64) {
                        self.left.send_replace((ask, Left::Later));
                    }
                    Ok(())
                }
                Ask::Input(input) if input.get("kind").and_then(Value::as_str) == Some("fill") => {
                    self.answer_card(&input);
                    Ok(())
                }
                Ask::Input(input) => {
                    if self.owner.lock().await.is_some() {
                        self.owner_input(&input).await
                    } else {
                        Ok(())
                    }
                }
            };
            if let Err(error) = done {
                self.screen.update(json!({ "error": error }));
            }
        }
    }

    async fn cast(&self, on: bool) -> Result<(), String> {
        let shown = self.shown.lock().expect("unpoisoned").clone();
        let Some(shown) = shown else {
            return Ok(());
        };
        let (cdp, session) = (shown.cdp.clone(), shown.session());
        let (method, params) = if on {
            ("Page.startScreencast", screencast(self.screen.fit()))
        } else {
            ("Page.stopScreencast", json!({}))
        };
        cdp.send(method, params, Some(&session)).await.map(drop)
    }

    async fn take(&self, since: u64) -> Result<(), String> {
        let mut gave = self.gave.subscribe();
        if self.owner.lock().await.is_some() {
            self.screen.update(json!({ "mode": "owner" }));
            return Ok(());
        }
        self.screen.update(json!({ "mode": "waiting" }));
        let tab = self
            .shown_tab()
            .map_or(Tab::Main, |shown| shown.tab.clone());
        let (running, open) = match self.open(&tab).await {
            Ok(opened) => opened,
            Err(error) => {
                self.screen.update(json!({ "mode": "idle" }));
                return Err(error);
            }
        };
        self.show(&running, &open, true).await;
        let held = tokio::select! {
            held = Arc::clone(&open.acting).lock_owned() => held,
            _ = gave.wait_for(|now| *now != since) => {
                self.screen.update(json!({ "mode": "idle" }));
                return Ok(());
            }
        };
        let mut owner = self.owner.lock().await;
        if *self.gave.borrow() != since {
            drop(held);
            self.screen.update(json!({ "mode": "idle" }));
            return Ok(());
        }
        self.held.send_replace(Some(open.tab.clone()));
        self.show(&running, &open, true).await;
        *owner = Some((open, held));
        drop(owner);
        self.leave_owner_footprint(trail::TAKEOVER).await;
        self.screen
            .update(json!({ "mode": "owner", "asked": null, "error": null }));
        Ok(())
    }

    async fn owner_input(&self, input: &Value) -> Result<(), String> {
        let shown = self.shown.lock().expect("unpoisoned").clone();
        let Some(shown) = shown else {
            return Ok(());
        };
        let (cdp, session) = (shown.cdp.clone(), shown.session());
        if input.get("kind").and_then(Value::as_str) == Some("pick") {
            return self.pick(&cdp, &session, input).await;
        }
        if input.get("kind").and_then(Value::as_str) == Some("size") {
            self.sizes.send_replace(Fit::of(input));
            return Ok(());
        }
        if input.get("kind").and_then(Value::as_str) == Some("mouse")
            && input.get("event").and_then(Value::as_str) == Some("down")
        {
            let x = input.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let y = input.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let found = in_world(&cdp, &session, &format!("({PICKABLE})({x}, {y})")).await?;
            if let Some(picker) = found.as_object() {
                let mut picker = picker.clone();
                picker.insert(String::from("x"), json!(x));
                picker.insert(String::from("y"), json!(y));
                self.screen.update(json!({ "picker": picker }));
                return Ok(());
            }
        }
        if let Some((method, params)) = owner_event(input) {
            cdp.send(method, params, Some(&session)).await?;
        }
        Ok(())
    }

    async fn auth(&self, input: &Value) -> Result<(), String> {
        let Some(id) = input.get("id").and_then(Value::as_u64) else {
            return Ok(());
        };
        let login = {
            let mut logins = self.logins.lock().expect("unpoisoned");
            let login = logins.take(id);
            self.screen.update(json!({ "login": logins.shown() }));
            login
        };
        let Some(login) = login else {
            return Ok(());
        };
        let given = match (
            input.get("username").and_then(Value::as_str),
            input.get("password").and_then(Value::as_str),
        ) {
            (Some(username), Some(password))
                if input.get("cancel").and_then(Value::as_bool) != Some(true) =>
            {
                Some((username, password))
            }
            _ => None,
        };
        answer_auth(&login, given).await
    }

    fn answer_card(&self, input: &Value) {
        let Some((id, answer)) = card::answer_of(input) else {
            return;
        };
        let waiting = {
            let mut card = self.card.lock().expect("unpoisoned");
            if card.as_ref().is_none_or(|waiting| waiting.id != id) {
                return;
            }
            card.take()
        };
        self.screen.update(json!({ "card": null }));
        if let Some(waiting) = waiting {
            let _ = waiting.answer.send(answer);
        }
    }

    fn card_seen(&self) -> Result<(), String> {
        if self.screen.watched() {
            Ok(())
        } else {
            Err(String::from(NO_WINDOW))
        }
    }

    async fn stored_secrets(&self, page: &Page<'_>) -> Vec<Kept> {
        let Some(accounts) = &self.config.accounts else {
            return Vec::new();
        };
        let Ok(origin) = page.evaluate("location.origin").await else {
            return Vec::new();
        };
        let Some(origin) = origin.as_str().filter(|origin| card::keepable(origin)) else {
            return Vec::new();
        };
        accounts
            .find(origin)
            .unwrap_or_default()
            .into_iter()
            .map(|account| Kept {
                value: account.password,
                origin: origin.to_owned(),
            })
            .collect()
    }

    fn hold(&self, pending: Pending) {
        let at = pending.at;
        *self.pending.lock().expect("unpoisoned") = Some(pending);
        let held = Arc::clone(&self.pending);
        tokio::spawn(async move {
            time::sleep(PENDING_WAIT).await;
            let mut held = held.lock().expect("unpoisoned");
            if held.as_ref().is_some_and(|pending| pending.at == at) {
                *held = None;
            }
        });
    }

    async fn settle_pending(&self, page: &Page<'_>) {
        let Some(pending) = self.pending.lock().expect("unpoisoned").take() else {
            return;
        };
        if pending.at.elapsed() > PENDING_WAIT {
            return;
        }
        let told = match settled(&look(page).await, &pending.origin) {
            Login::Past => match pending.accounts.keep(&pending.account) {
                Ok(()) => card::kept_now(&pending.account.site),
                Err(error) => format!("계정은 금고에 넣지 못했어요: {error}"),
            },
            Login::Asks => card::kept_never(&pending.account.site),
            Login::Left | Login::Stays => card::kept_away(&pending.account.site),
        };
        self.news.lock().expect("unpoisoned").push(told);
    }

    fn told_with_news(&self, text: String) -> String {
        let news = std::mem::take(&mut *self.news.lock().expect("unpoisoned"));
        if news.is_empty() {
            text
        } else {
            format!("{text}\n\n{}", news.join("\n"))
        }
    }

    fn released(&self, text: &str, stored: &[Kept]) -> Result<String, String> {
        let hidden = self.hidden.lock().expect("unpoisoned").with(stored);
        let origins = hidden.found_in(text);
        if origins.is_empty() {
            return Ok(text.to_owned());
        }
        self.locked
            .lock()
            .expect("unpoisoned")
            .extend(origins.iter().cloned());
        Err(format!(
            "dotori withheld this result whole because it held a password or code from the vault \
             or the owner. run_in_browser and read_page no longer work on {} until dotori's \
             browser starts again.",
            origins.join(", ")
        ))
    }

    async fn locked_here(&self, page: &Page<'_>) -> Result<(), String> {
        let origin = page.evaluate("location.origin").await?;
        let origin = origin.as_str().unwrap_or_default();
        if self.locked.lock().expect("unpoisoned").contains(origin) {
            return Err(format!(
                "a result on {origin} held a password or code, so your browser takes no code \
                 and shows nothing there until it starts again"
            ));
        }
        Ok(())
    }

    async fn close_others(&self, page: &Page<'_>) -> Result<bool, String> {
        let others = other_pages(page).await?;
        for other in &others {
            page.running
                .cdp
                .send("Target.closeTarget", json!({ "targetId": other }), None)
                .await?;
        }
        let gone = async {
            while !other_pages(page).await?.is_empty() {
                time::sleep(POLL).await;
            }
            Ok::<(), String>(())
        };
        if !others.is_empty() {
            time::timeout(CLOSE_WAIT, gone)
                .await
                .map_err(|_| String::from("another window of the browser did not close"))??;
        }
        Ok(!others.is_empty())
    }

    async fn ask_owner(&self, reason: &str) -> String {
        let mut asked = self.asked.subscribe();
        self.asked.send_modify(|asked| *asked += 1);
        let ask = *asked.borrow_and_update();
        let mut handed = self.handed.subscribe();
        let (since, _) = *handed.borrow_and_update();
        let mut left = self.left.subscribe();
        self.asking.store(ask, Ordering::SeqCst);
        self.show_main().await;
        self.screen.update(json!({ "asked": reason, "ask": ask }));
        let told = tokio::select! {
            back = time::timeout(ASK_WAIT, handed.wait_for(|(now, _)| *now != since)) => match back {
                Ok(back) => if back.is_ok_and(|back| back.1 == Back::Closed) {
                    windows_closed_told()
                } else {
                    handed_back_told()
                },
                Err(_) => {
                    self.screen.update(json!({ "asked": null }));
                    Told::happened(format!(
                        "The owner did not hand the browser back within {} minutes.",
                        ASK_WAIT.as_secs() / 60
                    ))
                    .next(
                        "You will not hear when they do, so ask them whether they are done \
                         before you use the browser.",
                    )
                    .text()
                }
            },
            _ = asked.wait_for(|now| *now != ask) => String::from(ASKED_AGAIN),
            how = left.wait_for(|(left, _)| *left == ask) => {
                self.screen.update(json!({ "asked": null }));
                match how.map(|how| how.1) {
                    Ok(Left::Closed) => closed_before_taken_told(),
                    _ => put_off_told(),
                }
            }
        };
        let _ = self
            .asking
            .compare_exchange(ask, 0, Ordering::SeqCst, Ordering::SeqCst);
        told
    }

    fn pinned(&self) -> bool {
        self.card_waits()
            || self.asking.load(Ordering::SeqCst) != 0
            || self.taking.load(Ordering::SeqCst)
            || self.held.borrow().is_some()
    }

    async fn show_main(&self) {
        let running = self.running.lock().await.clone();
        if let Some(running) = running
            && let Some(main) = running.tabs.of_tab(&Tab::Main)
        {
            self.show(&running, &main, true).await;
        }
    }

    fn shown_tab(&self) -> Option<Arc<OpenTab>> {
        self.shown
            .lock()
            .expect("unpoisoned")
            .as_ref()
            .map(|shown| Arc::clone(&shown.tab))
    }

    async fn show(&self, running: &Running, open: &Arc<OpenTab>, force: bool) {
        let showing = self.showing.lock().await;
        let before = {
            let mut shown = self.shown.lock().expect("unpoisoned");
            if shown
                .as_ref()
                .is_some_and(|now| Arc::ptr_eq(&now.tab, open))
            {
                return;
            }
            let elsewhere = self
                .held
                .borrow()
                .as_ref()
                .is_some_and(|held| *held != open.tab);
            if shown.is_some() && (elsewhere || (!force && self.pinned())) {
                return;
            }
            shown.replace(Shown {
                cdp: Arc::clone(&running.cdp),
                tab: Arc::clone(open),
            })
        };
        if let Some(before) = &before {
            before.tab.shown.store(false, Ordering::SeqCst);
        }
        open.shown.store(true, Ordering::SeqCst);
        let popup = open.popup.lock().expect("unpoisoned").is_some();
        let chooser = open.chooser.lock().expect("unpoisoned").clone();
        self.screen
            .update(json!({ "popup": popup, "picker": chooser }));
        if self.screen.watched() {
            if let Some(before) = before {
                let _ = running
                    .cdp
                    .send("Page.stopScreencast", json!({}), Some(&before.session()))
                    .await;
            }
            if let Err(error) = running
                .cdp
                .send(
                    "Page.startScreencast",
                    screencast(self.screen.fit()),
                    Some(&open.session_shown()),
                )
                .await
            {
                self.screen.update(json!({ "error": error }));
            }
        }
        drop(showing);
        let page = Page { running, tab: open };
        if let Ok(url) = page.evaluate("location.href").await
            && open.shown.load(Ordering::SeqCst)
        {
            self.screen.update(json!({ "url": url }));
        }
    }

    fn working(&self, on: bool) {
        let mut working = self.working.lock().expect("unpoisoned");
        if on {
            *working += 1;
        } else {
            *working = working.saturating_sub(1);
        }
        let free = !self.taking.load(Ordering::SeqCst) && self.held.borrow().is_none();
        if free {
            let mode = if *working > 0 { "agent" } else { "idle" };
            self.screen.update(json!({ "mode": mode }));
        }
    }

    async fn fit(&self, cdp: &Cdp, session: &str, fit: Option<Fit>) -> Result<(), String> {
        if !self.screen.set_fit(fit) {
            return Ok(());
        }
        match fit {
            Some(fit) => {
                cdp.send(
                    "Emulation.setDeviceMetricsOverride",
                    metrics(fit),
                    Some(session),
                )
                .await?;
            }
            None => {
                cdp.send(
                    "Emulation.clearDeviceMetricsOverride",
                    json!({}),
                    Some(session),
                )
                .await?;
            }
        }
        if self.screen.watched() {
            cdp.send("Page.stopScreencast", json!({}), Some(session))
                .await?;
            cdp.send("Page.startScreencast", screencast(fit), Some(session))
                .await?;
        }
        Ok(())
    }

    async fn follow_sizes(self: Arc<Self>) {
        let mut sizes = self.sizes.subscribe();
        while sizes.changed().await.is_ok() {
            let fit = *sizes.borrow_and_update();
            let owner = self.owner.lock().await;
            if owner.is_none() {
                continue;
            }
            let shown = self.shown.lock().expect("unpoisoned").clone();
            if let Some(shown) = shown
                && let Err(error) = self.fit(&shown.cdp, &shown.session(), fit).await
            {
                self.screen.update(json!({ "error": error }));
            }
            drop(owner);
        }
    }

    async fn unfit(&self) {
        let shown = self.shown.lock().expect("unpoisoned").clone();
        let Some(shown) = shown else {
            self.screen.set_fit(None);
            return;
        };
        let cdp = Arc::clone(&shown.cdp);
        if shown.tab.popup.lock().expect("unpoisoned").is_some() {
            let _ = cdp
                .send(
                    "Emulation.clearDeviceMetricsOverride",
                    json!({}),
                    Some(&shown.tab.session),
                )
                .await;
        }
        if let Err(error) = self.fit(&cdp, &shown.session(), None).await {
            eprintln!("dotori: the page was not laid out at its own size again: {error}");
        }
    }

    async fn give_back(&self, back: Back) -> bool {
        let Some(held) = self.owner.lock().await.take() else {
            return false;
        };
        self.held.send_replace(None);
        self.unfit().await;
        self.leave_owner_footprint(trail::RETURN).await;
        drop(held);
        self.hand_back(back);
        true
    }

    async fn leave_owner_footprint(&self, tool: &str) {
        if self.config.trail.is_none() {
            return;
        }
        let origin = async {
            let running = self.running.lock().await.clone();
            let running = running.filter(|running| running.cdp.open())?;
            let open = self.shown_tab()?;
            let page = Page {
                running: &running,
                tab: &open,
            };
            let origin = page.evaluate("location.origin").await.ok()?;
            skills::origin_of(origin.as_str()?)
        };
        if let Ok(Some(origin)) = time::timeout(CLOSE_WAIT, origin).await {
            self.leave(&Footprint::owner(&origin, tool));
        }
    }

    async fn origin_of_page(&self, page: &Page<'_>) -> Option<String> {
        if self.config.skills.is_none() && self.config.trail.is_none() {
            return None;
        }
        let origin = page.evaluate("location.origin").await.ok()?;
        skills::origin_of(origin.as_str()?)
    }

    fn leave(&self, footprint: &Footprint) {
        if let Some(trail) = &self.config.trail
            && let Err(error) = trail.step(footprint)
        {
            eprintln!("dotori: a footprint of the browser was not kept: {error}");
        }
    }

    fn hand_back(&self, back: Back) {
        self.handed.send_modify(|(handed, how)| {
            *handed += 1;
            *how = back;
        });
    }

    fn card_waits(&self) -> bool {
        self.card.lock().expect("unpoisoned").is_some()
    }

    async fn check_card(
        &self,
        tab: &Tab,
        id: u64,
        roles: &[(u64, Role)],
    ) -> Result<Checked, String> {
        if self.owner.lock().await.is_some() {
            return Err(owner_holds());
        }
        let (running, main) = self.open(tab).await?;
        let _acting = main.acting.lock().await;
        self.show(&running, &main, *tab == Tab::Main).await;
        let page = Page {
            running: &running,
            tab: &main,
        };
        if *tab == Tab::Main {
            self.settle_pending(&page).await;
        }
        let (frame, loader) = page.document().await?;
        let marked = page.marked(&loader);
        if marked.touched || marked.sealed {
            self.close_others(&page).await?;
            return Err(touched());
        }
        let refs = page.world(false).await?;
        let mut nodes = Vec::new();
        for (at, _) in roles {
            nodes.push((*at, node_of(&page, refs, *at).await?));
        }
        let checked = check_in_world(&page, &frame, id, roles, &nodes).await?;
        let text = |key: &str| {
            checked
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| String::from("the page gave no origin"))
        };
        let origin = text("origin")?;
        if !card::keepable(&origin) {
            return Err(format!(
                "this page is at {origin}, and dotori shows cards and fills logins only on https pages. Nothing was shown to the owner."
            ));
        }
        let ticked = checked
            .get("checks")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|check| Some((check.get("ref")?.as_u64()?, check.get("on")?.as_bool()?)))
            .collect();
        if self.close_others(&page).await? {
            page.mark(page.document().await?.1);
            return Err(touched());
        }
        Ok(Checked {
            origin,
            host: text("host")?,
            path: text("path").unwrap_or_default(),
            url: text("href")?,
            ticked,
            account: checked
                .get("account")
                .and_then(Value::as_str)
                .map(str::to_owned),
            loader,
            roles: roles.to_vec(),
            nodes,
        })
    }

    async fn wait_card(&self, id: u64, shown: Value) -> Waited {
        let (answer, answered) = oneshot::channel();
        *self.card.lock().expect("unpoisoned") = Some(Waiting { id, answer });
        self.show_main().await;
        self.screen.update(json!({ "card": shown }));
        let waited = match time::timeout(CARD_WAIT, answered).await {
            Ok(Ok(answer)) => Waited::Answer(answer),
            Ok(Err(_)) => Waited::Replaced,
            Err(_) => Waited::Lapsed,
        };
        let mut card = self.card.lock().expect("unpoisoned");
        if card.as_ref().is_some_and(|waiting| waiting.id == id) {
            *card = None;
            self.screen.update(json!({ "card": null }));
        }
        waited
    }

    async fn run_card(
        &self,
        tab: &Tab,
        card: &Checked,
        steps: Vec<Step>,
        logs_in: bool,
    ) -> Result<Ran, String> {
        if self.owner.lock().await.is_some() {
            return Err(Told::happened("the owner is using the browser now, so dotori filled nothing")
                .next("When you asked them to with ask_owner_in_browser, their handing it back arrives on the `decision` channel: ask again then.")
                .text());
        }
        let (running, main) = self.open(tab).await?;
        let _acting = main.acting.lock().await;
        self.working(true);
        let page = Page {
            running: &running,
            tab: &main,
        };
        let mut typed = Vec::new();
        let done = self.steps(&page, card, steps, &mut typed).await;
        let login = if logs_in && !typed.is_empty() && done.is_ok() {
            Some(after_button(&look(&page).await, &card.loader, &card.url))
        } else {
            None
        };
        let cleared = if typed.is_empty() {
            Ok(())
        } else {
            clear_typed(&page, card, &typed).await
        };
        let shown = match (cleared, page.guard().await) {
            (Err(error), _) | (_, Err(error)) => Err(error),
            (Ok(()), Ok(())) => page.snapshot().await,
        };
        let still = !typed.is_empty()
            && page
                .document()
                .await
                .is_ok_and(|(_, loader)| loader == card.loader);
        let stored = self.stored_secrets(&page).await;
        let stopped = page.marked(&card.loader).stopped;
        self.working(false);
        if stopped {
            return Err(String::from(IN_ADDRESS));
        }
        done?;
        let shown = self.released(&shown?, &stored)?;
        let shown = fetch::window(&shown, 0, SHOWN);
        Ok(Ran {
            page: if still {
                format!("{shown}\n\n{}", still_sealed())
            } else {
                shown
            },
            login,
        })
    }

    async fn steps(
        &self,
        page: &Page<'_>,
        card: &Checked,
        steps: Vec<Step>,
        typed: &mut Vec<i64>,
    ) -> Result<(), String> {
        let (frame, loader) = page.document().await?;
        if loader != card.loader {
            return Err(String::from(CHANGED));
        }
        if page.marked(&loader).touched {
            return Err(touched());
        }
        let again = check_in_world(page, &frame, 0, &card.roles, &card.nodes)
            .await
            .map_err(|error| format!("{error}. {CHANGED}"))?;
        if again.get("origin").and_then(Value::as_str) != Some(card.origin.as_str()) {
            return Err(String::from(CHANGED));
        }
        let world = fresh_world(page, &frame).await?;
        let mut plain = Vec::new();
        if steps.iter().any(|step| matches!(step, Step::Type(..))) {
            page.call_in(
                world,
                FILL_JS,
                vec![json!({ "value": "remember" }), json!({})],
            )
            .await?;
        }
        let node = |at: u64| {
            card.nodes
                .iter()
                .find(|(each, _)| *each == at)
                .map(|(_, node)| *node)
                .ok_or_else(|| String::from(CHANGED))
        };
        let on = |command: &'static str, at: u64, arg: Value| async move {
            let object = page
                .resolve(node(at)?, world)
                .await
                .map_err(|_| String::from(CHANGED))?;
            let done = page
                .call_in(
                    world,
                    FILL_JS,
                    vec![
                        json!({ "value": command }),
                        json!({ "value": arg }),
                        json!({ "objectId": object }),
                    ],
                )
                .await?;
            if done.get("error").is_some() {
                return Err(String::from(CHANGED));
            }
            Ok(done)
        };
        let click = |at: u64| async move { page.press_at(&on("at", at, Value::Null).await?).await };
        for step in steps {
            match step {
                Step::Type(at, value, secret) => {
                    if value.expose().is_empty() {
                        continue;
                    }
                    if !other_pages(page).await?.is_empty() {
                        return Err(String::from(OTHER_WINDOW));
                    }
                    let focused = on("focus", at, Value::Null).await?;
                    if focused.get("focused").and_then(Value::as_bool) != Some(true) {
                        return Err(format!(
                            "the cursor did not land in [{at}], so dotori typed nothing there and stopped"
                        ));
                    }
                    if secret {
                        self.hidden
                            .lock()
                            .expect("unpoisoned")
                            .add(value.expose(), &card.origin);
                        let mut marks = page.tab.marks.lock().expect("unpoisoned");
                        marks.sealed.insert(loader.clone());
                        marks
                            .typed
                            .entry(loader.clone())
                            .or_default()
                            .push(node(at)?);
                        drop(marks);
                        typed.push(node(at)?);
                    } else {
                        plain.push(node(at)?);
                    }
                    for event in key_events("Delete")? {
                        page.send("Input.dispatchKeyEvent", event).await?;
                    }
                    let still = on("focused", at, Value::Null).await?;
                    if still.get("focused").and_then(Value::as_bool) != Some(true)
                        || page.document().await?.1 != loader
                    {
                        return Err(format!(
                            "the cursor left [{at}] or the page moved, so dotori typed nothing there and stopped"
                        ));
                    }
                    page.send("Input.insertText", json!({ "text": value.expose() }))
                        .await?;
                    let landed = on("landed", at, json!(value.expose())).await?;
                    if landed.get("landed").and_then(Value::as_bool) != Some(true) {
                        return Err(format!(
                            "the page did not take what was typed into [{at}], so dotori stopped"
                        ));
                    }
                }
                Step::Set(at, on_now) => {
                    let now = on("checked", at, Value::Null).await?;
                    if now.get("checked").and_then(Value::as_bool) != Some(on_now) {
                        click(at).await?;
                    }
                }
                Step::Click(at) => click(at).await?,
            }
        }
        if typed.is_empty() {
            time::sleep(PRESS_PAUSE).await;
            return page.settle().await;
        }
        if page.left(&loader, SEAL_WAIT).await {
            page.loaded().await;
            return Ok(());
        }
        if page.document().await?.1 == loader {
            let changed = changed_nodes(page, world).await.unwrap_or_default();
            let mut marks = page.tab.marks.lock().expect("unpoisoned");
            let kept = marks.typed.entry(loader.clone()).or_default();
            for node in changed.into_iter().filter(|node| !plain.contains(node)) {
                if !kept.contains(&node) {
                    kept.push(node);
                }
                if !typed.contains(&node) {
                    typed.push(node);
                }
            }
        }
        Ok(())
    }

    async fn fill(&self, arguments: Value) -> Result<String, String> {
        let spec = FillSpec::parse(&arguments)?;
        self.card_seen()?;
        let id = self.next_card.fetch_add(1, Ordering::SeqCst);
        let card = self.check_card(&Tab::Main, id, &spec.roles()).await?;
        let carried = spec
            .login()
            .and_then(|_| self.carried.lock().expect("unpoisoned").take())
            .and_then(|carried| carried.to(&card.origin, Instant::now()));
        let offer = self.offer(&spec, &card.origin, card.account.clone().or(carried));
        let mut shown = spec.shown(
            id,
            &card.host,
            &card.ticked,
            offer.as_ref().map(|(_, offer)| offer),
        );
        shown["ticket"] = ticket_of(&arguments);
        let (at, values, checks, keep) = match self.wait_card(id, shown).await {
            Waited::Answer(Answer::Press {
                at,
                values,
                checks,
                keep,
            }) => (at, values, checks, keep),
            Waited::Answer(_) => return Ok(card::closed(&spec.title, false)),
            Waited::Lapsed => return Ok(card::closed(&spec.title, true)),
            Waited::Replaced => {
                return Err(String::from(
                    "a newer card took this card's place before the owner answered",
                ));
            }
        };
        let link = at != spec.submit.at;
        if link && !spec.links.iter().any(|named| named.at == at) {
            return Err(String::from(
                "the window pressed an element the card does not have, so dotori filled nothing",
            ));
        }
        if !link
            && let Some(refused) = spec
                .too_long(&values)
                .or_else(|| keep.as_ref().and_then(card::Keep::too_long))
        {
            return Err(refused);
        }
        let typed = |at: u64| {
            values
                .iter()
                .find(|(field, _)| *field == at)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        let mut steps = Vec::new();
        let mut filled = Vec::new();
        let mut set = Vec::new();
        if !link {
            for field in &spec.fields {
                let value = typed(field.at);
                if !value.is_empty() {
                    filled.push(field.at);
                }
                steps.push(Step::Type(
                    field.at,
                    Secret::new(value),
                    field.kind != card::Kind::Text,
                ));
            }
            for check in &spec.checks {
                if let Some((_, on)) = checks.iter().find(|(at, _)| *at == check.at) {
                    steps.push(Step::Set(check.at, *on));
                    set.push((check.at, *on));
                }
            }
        }
        steps.push(Step::Click(at));
        let to_keep = match (offer, keep) {
            (Some((accounts, _)), Some(keep)) if !link => account_of(&spec, &card, typed, &keep)
                .map(|account| (accounts, account))
                .map_err(Keeping::Failed),
            (Some(_), None) if !link => Err(Keeping::Left),
            _ => Err(Keeping::Unoffered),
        };
        let ran = self
            .run_card(&Tab::Main, &card, steps, to_keep.is_ok())
            .await?;
        if !link && let Some(field) = spec.id_only() {
            *self.carried.lock().expect("unpoisoned") =
                Carried::new(&card.origin, &typed(field.at), Instant::now());
        }
        let keeping = match to_keep {
            Err(keeping) => keeping,
            Ok((accounts, account)) => match ran.login {
                Some(Login::Past) => match accounts.keep(&account) {
                    Ok(()) => Keeping::Kept(account.site),
                    Err(error) => Keeping::Failed(error),
                },
                Some(Login::Asks) => Keeping::Refused(account.site),
                Some(Login::Left | Login::Stays) | None => {
                    self.hold(Pending {
                        accounts,
                        account,
                        origin: card.origin.clone(),
                        at: Instant::now(),
                    });
                    Keeping::Waiting
                }
            },
        };
        let told = card::pressed(&spec, at, &filled, &set, &keeping);
        Ok(format!("{told}\n\nThe page now:\n{}", ran.page))
    }

    fn offer(
        &self,
        spec: &FillSpec,
        origin: &str,
        known: Option<String>,
    ) -> Option<(Arc<dyn Accounts>, Offer)> {
        let accounts = self.config.accounts.clone()?;
        spec.login()?;
        accounts.room(origin).ok()?;
        let kept = accounts.find(origin).ok()?;
        let offer = Offer::of(spec, &kept, known)?;
        Some((accounts, offer))
    }

    async fn log_in(&self, tab: &Tab, pick: Pick, arguments: Value) -> Result<String, String> {
        let spec = LogInSpec::parse(&arguments)?;
        let accounts = self
            .config
            .accounts
            .clone()
            .ok_or("this dotori keeps no accounts")?;
        let id = self.next_card.fetch_add(1, Ordering::SeqCst);
        let card = self.check_card(tab, id, &spec.roles()).await?;
        let origin = card.origin.clone();
        let kept: Vec<Account> = accounts
            .find(&origin)?
            .into_iter()
            .filter(|account| account.origin == origin)
            .filter(|account| spec.id.is_none() || account.id.is_some())
            .filter(|account| {
                spec.account.is_none() || account.id.as_deref() == spec.account.as_deref()
            })
            .collect();
        if kept.is_empty() {
            return Err(Told::happened(format!(
                "the vault keeps no account for {origin} that fits these fields{}, so nothing was filled",
                spec.account
                    .as_deref()
                    .map(|id| format!(" with the id {id}"))
                    .unwrap_or_default()
            ))
            .next("To link one, show the owner a login card with ask_owner_to_fill.")
            .text());
        }
        let Some(password) = spec.password else {
            return self.type_id(tab, &card, &spec, &kept).await;
        };
        let on_its_page = |account: &&Account| account.page.as_deref() == Some(card.path.as_str());
        let trusted: Vec<&Account> = kept.iter().filter(|account| account.trusted).collect();
        let (account, asked) = match trusted.as_slice() {
            [one] if on_its_page(one) => ((*one).clone(), false),
            _ => match pick {
                Pick::Owner => match self
                    .pick_account((id, ticket_of(&arguments)), &card, &kept, &*accounts)
                    .await?
                {
                    Ok(account) => (account, true),
                    Err(told) => return Ok(told),
                },
                Pick::Nobody => return Err(needs_a_pick(&origin, &trusted)),
            },
        };
        let mut steps = Vec::new();
        if let (Some(at), Some(id)) = (spec.id, account.id.clone()) {
            steps.push(Step::Type(at, Secret::new(id), false));
        }
        steps.push(Step::Type(password, account.password.clone(), true));
        steps.push(Step::Click(spec.submit));
        let ran = self.run_card(tab, &card, steps, false).await?;
        Ok(format!(
            "{}\n\nThe page now:\n{}",
            card::logged_in(&account.site, account.id.as_deref(), asked),
            ran.page
        ))
    }

    async fn type_id(
        &self,
        tab: &Tab,
        card: &Checked,
        spec: &LogInSpec,
        kept: &[Account],
    ) -> Result<String, String> {
        let [account] = kept else {
            return Err(format!(
                "the vault keeps several accounts for {}; give `account`, the id the owner wants, so nothing was filled",
                card.origin
            ));
        };
        let (Some(at), Some(id)) = (spec.id, account.id.clone()) else {
            return Err(String::from("the kept account has no id to type"));
        };
        let ran = self
            .run_card(
                tab,
                card,
                vec![
                    Step::Type(at, Secret::new(id.clone()), false),
                    Step::Click(spec.submit),
                ],
                false,
            )
            .await?;
        Ok(format!(
            "{}\n\nThe page now:\n{}",
            card::typed_id(&account.site, &id),
            ran.page
        ))
    }

    async fn pick_account(
        &self,
        (id, ticket): (u64, Value),
        card: &Checked,
        kept: &[Account],
        accounts: &dyn Accounts,
    ) -> Result<Result<Account, String>, String> {
        self.card_seen()?;
        let site = kept
            .first()
            .map(|account| account.site.clone())
            .unwrap_or_default();
        let shown = json!({
            "id": id,
            "kind": "log_in",
            "ticket": ticket,
            "site": site,
            "accounts": kept
                .iter()
                .map(|account| account.id.as_deref().map(card::shortened))
                .collect::<Vec<_>>(),
            "ids": kept
                .iter()
                .map(|account| account.id.as_deref())
                .collect::<Vec<_>>(),
            "host": card.host,
            "path": card.path,
        });
        let (trust, picked) = match self.wait_card(id, shown).await {
            Waited::Answer(Answer::Allow { trust, account }) => (trust, account),
            Waited::Answer(_) => return Ok(Err(card::declined(&site))),
            Waited::Lapsed => return Ok(Err(card::closed(&format!("{site} 로그인"), true))),
            Waited::Replaced => {
                return Err(String::from(
                    "a newer card took this card's place before the owner answered",
                ));
            }
        };
        let mut account = kept
            .get(picked)
            .cloned()
            .ok_or("the window picked an account the card does not have")?;
        let now = accounts.find(&card.origin)?;
        if !now.contains(&account) {
            return Err(String::from(
                "the account changed or was unlinked while the owner was asked, so nothing was filled; ask again if it is still wanted",
            ));
        }
        if trust {
            for mut other in now
                .into_iter()
                .filter(|other| other.trusted && *other != account)
            {
                other.trusted = false;
                accounts.keep(&other)?;
            }
            account.trusted = true;
            account.page = Some(card.path.clone());
            accounts.keep(&account)?;
        }
        Ok(Ok(account))
    }

    async fn pick(&self, cdp: &Cdp, session: &str, input: &Value) -> Result<(), String> {
        let picker = self.screen.state.lock().expect("unpoisoned")["picker"].clone();
        self.screen.update(json!({ "picker": null }));
        if let Some(open) = self.shown_tab() {
            open.chooser.lock().expect("unpoisoned").take();
        }
        if input.get("cancel").and_then(Value::as_bool) == Some(true) || picker.is_null() {
            return Ok(());
        }
        match picker.get("kind").and_then(Value::as_str) {
            Some("files") => {
                let files = input.get("files").cloned().unwrap_or_else(|| json!([]));
                let node = picker.get("node").cloned().unwrap_or(Value::Null);
                let at = picker
                    .get("session")
                    .and_then(Value::as_str)
                    .unwrap_or(session);
                cdp.send(
                    "DOM.setFileInputFiles",
                    json!({ "files": files, "backendNodeId": node }),
                    Some(at),
                )
                .await
                .map(drop)
            }
            Some("select" | "value") => {
                let x = picker.get("x").and_then(Value::as_f64).unwrap_or(0.0);
                let y = picker.get("y").and_then(Value::as_f64).unwrap_or(0.0);
                let chosen = input.get("value").cloned().unwrap_or(Value::Null);
                in_world(cdp, session, &format!("({CHOOSE})({x}, {y}, {chosen})"))
                    .await
                    .map(drop)
            }
            _ => Ok(()),
        }
    }

    async fn upload(&self, arguments: Value) -> Result<String, String> {
        let upload = Upload::parse(&arguments)?;
        if self.owner.lock().await.is_some() {
            return Err(owner_holds());
        }
        if self.card_waits() {
            return Err(card_waiting());
        }
        let (running, main) = self.open(&Tab::Main).await?;
        let _acting = main.acting.lock().await;
        self.show(&running, &main, false).await;
        let page = Page {
            running: &running,
            tab: &main,
        };
        self.locked_here(&page).await?;
        self.settle_pending(&page).await;
        let href = page.evaluate("location.href").await?;
        upload.on_site(href.as_str().unwrap_or_default())?;
        self.working(true);
        let put = self.put_files(&page, &upload).await;
        let shown = match put {
            Ok(()) => match page.guard().await {
                Ok(()) => page.snapshot().await,
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        };
        let stored = self.stored_secrets(&page).await;
        self.working(false);
        let shown = self.released(&shown?, &stored)?;
        Ok(format!(
            "Put into the page: {}. The page now:\n{}",
            upload.names(),
            fetch::window(&shown, 0, SHOWN)
        ))
    }

    async fn put_files(&self, page: &Page<'_>, upload: &Upload) -> Result<(), String> {
        let target = match upload.at {
            Some(at) => Some((at, file_target(page, at).await?)),
            None => None,
        };
        let chosen = match target {
            Some((_, Target::Input { node, multiple })) => {
                fits(upload, multiple)?;
                page.send(
                    "DOM.setFileInputFiles",
                    json!({ "files": upload.files, "backendNodeId": node }),
                )
                .await?;
                return page.settle().await;
            }
            Some((at, Target::Other(node))) if upload.drop => {
                return drop_files(page, at, node, &upload.files).await;
            }
            Some((at, Target::Other(node))) => match chooser(page.tab) {
                Some(open) => open,
                None => {
                    let (frame, _) = page.document().await?;
                    let world = fresh_world(page, &frame).await?;
                    page.press_at(&point_of(page, world, at, node).await?)
                        .await?;
                    let opened = async {
                        loop {
                            if let Some(open) = chooser(page.tab) {
                                return open;
                            }
                            time::sleep(POLL).await;
                        }
                    };
                    time::timeout(CHOOSER_WAIT, opened).await.map_err(|_| {
                        format!(
                            "pressing [{at}] opened no file chooser, so dotori put no file in; name the file input or the drop area instead"
                        )
                    })?
                }
            },
            None => chooser(page.tab).ok_or(NO_CHOOSER)?,
        };
        fits(
            upload,
            chosen.get("multiple").and_then(Value::as_bool) == Some(true),
        )?;
        let session = chosen
            .get("session")
            .and_then(Value::as_str)
            .unwrap_or(&page.tab.session);
        let tree = page
            .running
            .cdp
            .send("Page.getFrameTree", json!({}), Some(session))
            .await?;
        let frame = chosen
            .get("frame")
            .and_then(Value::as_str)
            .unwrap_or_default();
        upload.on_site(&frame_url(&tree["frameTree"], frame).unwrap_or_default())?;
        page.running
            .cdp
            .send(
                "DOM.setFileInputFiles",
                json!({ "files": upload.files, "backendNodeId": chosen["node"] }),
                Some(session),
            )
            .await?;
        page.tab.chooser.lock().expect("unpoisoned").take();
        if page.tab.shown.load(Ordering::SeqCst) {
            self.screen.update(json!({ "picker": null }));
        }
        page.settle().await
    }

    /// Writes the open browser's cookies for the owner's other PCs every so often, while this
    /// PC holds the browser. A browser that is not open is not started for it.
    pub async fn share_logins(self: Arc<Self>, holds: impl Fn() -> bool) {
        let Some(logins) = self.config.logins.clone() else {
            return;
        };
        let mut every = time::interval(LOGINS_EVERY);
        let mut written: Option<Vec<Value>> = None;
        loop {
            every.tick().await;
            if !holds() {
                continue;
            }
            let cdp = match self.running.lock().await.as_deref() {
                Some(running) if running.cdp.open() => Arc::clone(&running.cdp),
                _ => continue,
            };
            take_logins(&cdp, logins.as_ref()).await;
            let Ok(reply) = cdp.send("Storage.getCookies", json!({}), None).await else {
                continue;
            };
            let cookies = reply
                .get("cookies")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if written.as_ref() == Some(&cookies) {
                continue;
            }
            let copy = LoginCopy {
                at: now_ms(),
                cookies: Secret::new(cookies.clone()),
            };
            match logins.keep_ours(&copy) {
                Ok(()) => written = Some(cookies),
                Err(error) => eprintln!("dotori: the browser's logins were not kept: {error}"),
            }
        }
    }

    /// The tools that drive this browser, for every session and coding agent.
    pub fn tools(self: &Arc<Self>) -> Vec<Box<dyn Tool>> {
        self.tools_where(false)
    }

    /// The tools that reach the owner through the chat window, for the main session alone.
    pub fn owner_tools(self: &Arc<Self>) -> Vec<Box<dyn Tool>> {
        self.tools_where(true)
    }

    fn tools_where(self: &Arc<Self>, owner: bool) -> Vec<Box<dyn Tool>> {
        ACTIONS
            .into_iter()
            .filter(|action| action.owner_only() == owner)
            .map(|action| {
                Box::new(BrowserTool {
                    browser: Arc::clone(self),
                    action,
                }) as Box<dyn Tool>
            })
            .collect()
    }

    fn executable(&self) -> Result<Chosen, String> {
        let mut install = self.install.lock().expect("unpoisoned");
        if matches!(&*install, Install::Ready(chosen) if !chosen.executable.is_file()) {
            *install = Install::Failed(String::from("the browser is no longer where it was"));
        }
        match &*install {
            Install::Ready(chosen) => Ok(chosen.clone()),
            Install::Fetching => Err(String::from(
                "dotori is downloading its own browser for the first time; try again in a few minutes",
            )),
            Install::Failed(error) => {
                if let Some(found) = start(&self.config) {
                    *install = Install::Ready(found.clone());
                    return Ok(found);
                }
                let error =
                    format!("dotori's browser could not be downloaded, trying again: {error}");
                *install = Install::Fetching;
                fetch(Arc::clone(&self.install), self.config.downloads.clone());
                Err(error)
            }
        }
    }

    async fn open(&self, tab: &Tab) -> Result<(Arc<Running>, Arc<OpenTab>), String> {
        let running = {
            let mut running = self.running.lock().await;
            let alive = running.as_ref().is_some_and(|current| current.cdp.open());
            if !alive {
                if let Some(ended) = running.take() {
                    let _ = ended.child.lock().await.kill().await;
                }
                let launched = Arc::new(self.launch().await?);
                tokio::spawn(close_idle_tabs(Arc::downgrade(&launched)));
                *running = Some(launched);
            }
            running
                .clone()
                .ok_or_else(|| String::from("the browser is not running"))?
        };
        let open = running.tab(tab).await?;
        running.close_tabs(false).await;
        Ok((running, open))
    }

    async fn forget(&self) {
        if let Some(ended) = self.running.lock().await.take() {
            let _ = ended.child.lock().await.kill().await;
        }
    }

    async fn close_left_over(&self, profile: &Path) {
        let Ok(port) = std::fs::read_to_string(profile.join("DevToolsActivePort")) else {
            return;
        };
        let mut lines = port.lines();
        let (Some(port), Some(path)) = (lines.next(), lines.next()) else {
            return;
        };
        let Ok(cdp) = Cdp::connect(&format!("ws://127.0.0.1:{}{}", port.trim(), path.trim())).await
        else {
            return;
        };
        let _ = cdp.send("Browser.close", json!({}), None).await;
        let _ = time::timeout(CLOSE_WAIT, async {
            while cdp.open() {
                time::sleep(POLL).await;
            }
        })
        .await;
        time::sleep(SETTLE).await;
    }

    async fn launch(&self) -> Result<Running, String> {
        let chosen = self.executable()?;
        let executable = chosen.executable;
        let profile = profile_for(&self.config.profiles, chosen.kind);
        std::fs::create_dir_all(&profile).map_err(|error| error.to_string())?;
        self.close_left_over(&profile).await;
        forget_passwords(&profile)?;
        let trying = time::Instant::now();
        let (child, cdp, version) = loop {
            let mut command = devtools_command(&executable);
            command
                .arg(format!("--user-data-dir={}", profile.display()))
                .arg(format!(
                    "--disk-cache-dir={}",
                    profile.join("Cache").display()
                ))
                .arg("--no-first-run")
                .arg("--no-default-browser-check")
                .arg("--disable-blink-features=AutomationControlled")
                .arg("--disable-features=FedCm,WebIdentityDigitalCredentials")
                .arg("about:blank")
                .kill_on_drop(true);
            command
                .arg("--headless=new")
                .arg(format!("--window-size={WIDTH},{HEIGHT}"));
            if root() {
                command.arg("--no-sandbox");
            }
            for hidden in &self.config.hidden_env {
                command.env_remove(hidden);
            }
            let mut child = dotori_native::spawn_async(&mut command)
                .map_err(|error| format!("cannot start {}: {error}", executable.display()))?;
            let cdp = Arc::new(devtools(&mut child).await?);
            let started =
                time::timeout(START_WAIT, cdp.send("Browser.getVersion", json!({}), None))
                    .await
                    .map_err(|_| String::from("the browser did not start in time"))?;
            match started {
                Ok(version) => break (child, cdp, version),
                Err(error) => {
                    if time::timeout(SETTLE, child.wait()).await.is_err() {
                        return Err(error);
                    }
                    if trying.elapsed() > CLOSE_WAIT {
                        return Err(String::from(
                            "the browser ended at once; is its profile open in another window?",
                        ));
                    }
                }
            }
        };
        let targets = cdp.send("Target.getTargets", json!({}), None).await?;
        let existing = targets
            .get("targetInfos")
            .and_then(Value::as_array)
            .and_then(|targets| {
                targets
                    .iter()
                    .find(|target| target.get("type").and_then(Value::as_str) == Some("page"))
            })
            .and_then(|target| target.get("targetId").and_then(Value::as_str))
            .map(str::to_owned);
        let target = match existing {
            Some(target) => target,
            None => text_at(
                &cdp.send("Target.createTarget", json!({ "url": "about:blank" }), None)
                    .await?,
                "targetId",
            )?,
        };
        let attached = cdp
            .send(
                "Target.attachToTarget",
                json!({ "targetId": target, "flatten": true }),
                None,
            )
            .await?;
        let session = text_at(&attached, "sessionId")?;
        let events = cdp
            .events()
            .ok_or("the browser's events are already taken")?;
        self.logins.lock().expect("unpoisoned").clear();
        self.locked.lock().expect("unpoisoned").clear();
        self.screen.update(json!({ "login": null }));
        let agent = version
            .get("userAgent")
            .and_then(Value::as_str)
            .filter(|agent| agent.contains("HeadlessChrome"))
            .map(plain_agent);
        let frame = ready_page(&cdp, &session, agent.as_ref()).await?;
        let main = Arc::new(OpenTab::new(Tab::Main, target, session.clone(), frame));
        let tabs = Arc::new(Tabs::default());
        tabs.add(&main);
        let watcher = tokio::spawn(watch(
            Arc::clone(&cdp),
            events,
            Arc::clone(&self.screen),
            Arc::clone(&self.logins),
            (Arc::clone(&tabs), Arc::clone(&self.hidden)),
            agent.clone(),
        ));
        cdp.send(
            "Target.setDiscoverTargets",
            json!({ "discover": true }),
            None,
        )
        .await?;
        cdp.send(
            "Target.setAutoAttach",
            json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
            None,
        )
        .await?;
        main.shown.store(true, Ordering::SeqCst);
        *self.shown.lock().expect("unpoisoned") = Some(Shown {
            cdp: Arc::clone(&cdp),
            tab: Arc::clone(&main),
        });
        if let Some(fit) = self.screen.fit() {
            cdp.send(
                "Emulation.setDeviceMetricsOverride",
                metrics(fit),
                Some(&session),
            )
            .await?;
        }
        if self.screen.watched() {
            cdp.send(
                "Page.startScreencast",
                screencast(self.screen.fit()),
                Some(&session),
            )
            .await?;
        }
        if let Some(logins) = &self.config.logins {
            take_logins(&cdp, logins.as_ref()).await;
        }
        Ok(Running {
            child: Mutex::new(child),
            cdp,
            watcher,
            screen: Arc::clone(&self.screen),
            tabs,
            opening: Mutex::new(()),
            agent,
        })
    }
}

impl Running {
    async fn tab(&self, tab: &Tab) -> Result<Arc<OpenTab>, String> {
        if let Some(open) = self.tabs.of_tab(tab) {
            open.touch();
            return Ok(open);
        }
        let _opening = self.opening.lock().await;
        if let Some(open) = self.tabs.of_tab(tab) {
            open.touch();
            return Ok(open);
        }
        self.close_tabs(true).await;
        let mut arrived = self.tabs.arrived.subscribe();
        let made = self
            .cdp
            .send("Target.createTarget", json!({ "url": "about:blank" }), None)
            .await?;
        let target = text_at(&made, "targetId")?;
        let session = time::timeout(
            START_WAIT,
            arrived.wait_for(|arrived| arrived.contains_key(&target)),
        )
        .await
        .map_err(|_| String::from("the browser opened no tab in time"))
        .and_then(|seen| {
            seen.map_err(|_| String::from("the browser closed"))?
                .get(&target)
                .cloned()
                .ok_or_else(|| String::from("the browser opened no tab"))
        });
        let ready = match session {
            Ok(session) => self.ready_tab(tab, &target, session).await,
            Err(error) => Err(error),
        };
        self.tabs
            .arrived
            .send_if_modified(|arrived| arrived.remove(&target).is_some());
        if ready.is_err() {
            self.tabs.gone(&target);
            let _ = self
                .cdp
                .send("Target.closeTarget", json!({ "targetId": target }), None)
                .await;
        }
        ready
    }

    async fn ready_tab(
        &self,
        tab: &Tab,
        target: &str,
        session: String,
    ) -> Result<Arc<OpenTab>, String> {
        let frame = ready_page(&self.cdp, &session, self.agent.as_ref()).await?;
        let open = Arc::new(OpenTab::new(tab.clone(), target.to_owned(), session, frame));
        self.tabs.add(&open);
        self.cdp
            .send(
                "Runtime.runIfWaitingForDebugger",
                json!({}),
                Some(&open.session),
            )
            .await?;
        Ok(open)
    }

    async fn close_tabs(&self, making_room: bool) {
        let mut open = self.tabs.all();
        let mut closing: Vec<Arc<OpenTab>> = open.extract_if(.., |each| each.idle()).collect();
        if making_room && open.len() >= MOST_TABS {
            let spare = open
                .iter()
                .filter(|each| {
                    each.tab != Tab::Main
                        && !each.shown.load(Ordering::SeqCst)
                        && each.acting.try_lock().is_ok()
                })
                .min_by_key(|each| *each.used.lock().expect("unpoisoned"))
                .cloned();
            closing.extend(spare);
        }
        for each in closing {
            self.tabs.gone(&each.target);
            let _ = self
                .cdp
                .send(
                    "Target.closeTarget",
                    json!({ "targetId": each.target }),
                    None,
                )
                .await;
        }
    }
}

async fn close_idle_tabs(running: std::sync::Weak<Running>) {
    let mut every = time::interval(TAB_IDLE / 2);
    every.tick().await;
    loop {
        every.tick().await;
        match running.upgrade() {
            Some(running) if running.cdp.open() => running.close_tabs(false).await,
            _ => return,
        }
    }
}

async fn ready_page(cdp: &Cdp, session: &str, agent: Option<&Value>) -> Result<String, String> {
    let page = |method: &'static str, params: Value| cdp.send(method, params, Some(session));
    page("Page.enable", json!({})).await?;
    guard_documents(cdp, session).await?;
    keep_sign_in_in_page(cdp, session).await?;
    if let Some(agent) = agent {
        page("Emulation.setUserAgentOverride", agent.clone()).await?;
    }
    let tree = page("Page.getFrameTree", json!({})).await?;
    page(
        "Page.setInterceptFileChooserDialog",
        json!({ "enabled": true }),
    )
    .await?;
    tree.pointer("/frameTree/frame/id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| String::from("the page has no frame"))
}

async fn take_logins(cdp: &Cdp, logins: &dyn Logins) {
    let Some(theirs) = logins.newer() else {
        return;
    };
    if let Err(error) = cdp.send("Storage.clearCookies", json!({}), None).await {
        eprintln!("dotori: the logins from another PC were not taken: {error}");
        return;
    }
    let mut refused = 0;
    for cookie in theirs.cookies.expose().iter().map(settable) {
        if cdp
            .send("Storage.setCookies", json!({ "cookies": [cookie] }), None)
            .await
            .is_err()
        {
            refused += 1;
        }
    }
    if refused > 0 {
        eprintln!("dotori: {refused} cookies from another PC did not fit this browser");
    }
    if let Err(error) = logins.taken(theirs.at) {
        eprintln!("dotori: the logins from another PC may be taken again: {error}");
    }
}

/// A cookie as `Storage.getCookies` gives it, cut to what `Storage.setCookies` takes.
pub(crate) fn settable(cookie: &Value) -> Value {
    const KEPT: [&str; 11] = [
        "name",
        "value",
        "domain",
        "path",
        "secure",
        "httpOnly",
        "sameSite",
        "expires",
        "priority",
        "sourceScheme",
        "partitionKey",
    ];
    let mut kept = serde_json::Map::new();
    for key in KEPT {
        if let Some(value) = cookie.get(key) {
            kept.insert(key.to_owned(), value.clone());
        }
    }
    if cookie.get("session").and_then(Value::as_bool) == Some(true) {
        kept.remove("expires");
    }
    Value::Object(kept)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn fetch(install: Arc<std::sync::Mutex<Install>>, downloads: PathBuf) {
    if tokio::runtime::Handle::try_current().is_err() {
        *install.lock().expect("unpoisoned") =
            Install::Failed(String::from("no runtime to download the browser on"));
        return;
    }
    tokio::spawn(async move {
        let done = match chrome::ensure(&downloads).await {
            Ok(executable) => Install::Ready(Chosen {
                executable,
                kind: Kind::Testing,
            }),
            Err(error) => {
                eprintln!("dotori: the browser could not be downloaded: {error}");
                Install::Failed(error)
            }
        };
        *install.lock().expect("unpoisoned") = done;
    });
}

fn forget_passwords(profile: &Path) -> Result<(), String> {
    let path = profile.join("Default").join("Preferences");
    let mut preferences = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({})),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    if !preferences.is_object() {
        preferences = json!({});
    }
    preferences["credentials_enable_service"] = json!(false);
    preferences["credentials_enable_autosignin"] = json!(false);
    if !preferences["profile"].is_object() {
        preferences["profile"] = json!({});
    }
    preferences["profile"]["password_manager_enabled"] = json!(false);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let draft = path.with_extension("dotori-new");
    std::fs::write(&draft, preferences.to_string()).map_err(|error| error.to_string())?;
    std::fs::rename(&draft, &path).map_err(|error| error.to_string())
}

/// The user agent a windowed Chrome of the same version sends, and its client hints.
pub(crate) fn plain_agent(agent: &str) -> Value {
    let agent = agent.replace("HeadlessChrome", "Chrome");
    let version = agent
        .split("Chrome/")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or("0");
    let major = version.split('.').next().unwrap_or("0");
    let platform = if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(windows) {
        "Windows"
    } else {
        "Linux"
    };
    json!({
        "userAgent": agent,
        "userAgentMetadata": {
            "brands": [
                { "brand": "Chromium", "version": major },
                { "brand": "Not_A Brand", "version": "24" }
            ],
            "fullVersionList": [
                { "brand": "Chromium", "version": version },
                { "brand": "Not_A Brand", "version": "24.0.0.0" }
            ],
            "fullVersion": version,
            "platform": platform,
            "platformVersion": "",
            "architecture": if cfg!(target_arch = "aarch64") { "arm" } else { "x86" },
            "model": "",
            "mobile": false
        }
    })
}

async fn watch(
    cdp: Arc<Cdp>,
    mut events: tokio::sync::mpsc::UnboundedReceiver<Value>,
    screen: Arc<Screen>,
    logins: SharedChallenges,
    (tabs, hidden): (Arc<Tabs>, Arc<std::sync::Mutex<Hidden>>),
    agent: Option<Value>,
) {
    let mut outside_checked = false;
    while let Some(event) = events.recv().await {
        let session = event.get("sessionId").and_then(Value::as_str);
        let params = event.get("params").cloned().unwrap_or(Value::Null);
        let reply = match event.get("method").and_then(Value::as_str) {
            Some("Page.javascriptDialogOpening") => {
                let accept = matches!(
                    params.get("type").and_then(Value::as_str),
                    Some("alert" | "beforeunload")
                );
                Some(("Page.handleJavaScriptDialog", json!({ "accept": accept })))
            }
            Some("FedCm.dialogShown") => Some((
                "FedCm.dismissDialog",
                json!({ "dialogId": params.get("dialogId").cloned().unwrap_or(Value::Null) }),
            )),
            Some("Target.attachedToTarget") => {
                attached(&cdp, &screen, &tabs, session, &params, agent.clone());
                None
            }
            Some("Target.detachedFromTarget") => {
                if let Some(gone) = params.get("sessionId").and_then(Value::as_str) {
                    tabs.left(gone);
                }
                None
            }
            Some("Target.targetDestroyed") => {
                let gone = params
                    .get("targetId")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                tabs.arrived
                    .send_if_modified(|arrived| arrived.remove(gone).is_some());
                let back = tabs.gone(gone).filter(|open| {
                    let mut popup = open.popup.lock().expect("unpoisoned");
                    let closed = popup.as_ref().is_some_and(|(target, _)| target == gone);
                    if closed {
                        *popup = None;
                        open.chooser.lock().expect("unpoisoned").take();
                    }
                    closed && open.shown.load(Ordering::SeqCst)
                });
                if let Some(open) = back {
                    screen.update(json!({ "popup": false, "picker": null }));
                    if screen.watched() {
                        let _ = cdp
                            .send(
                                "Page.startScreencast",
                                screencast(screen.fit()),
                                Some(&open.session),
                            )
                            .await;
                    }
                }
                None
            }
            Some("Page.fileChooserOpened") => {
                if let Some(open) = tabs.of_session(session) {
                    let chooser = json!({
                        "kind": "files",
                        "multiple": params.get("mode").and_then(Value::as_str) == Some("selectMultiple"),
                        "node": params.get("backendNodeId").cloned().unwrap_or(Value::Null),
                        "frame": params.get("frameId").cloned().unwrap_or(Value::Null),
                        "session": session,
                    });
                    *open.chooser.lock().expect("unpoisoned") = Some(chooser.clone());
                    if open.shown.load(Ordering::SeqCst) {
                        screen.update(json!({ "picker": chooser }));
                    }
                }
                None
            }
            Some("Page.screencastFrame") => {
                let meta = |name: &str| {
                    params
                        .pointer(&format!("/metadata/{name}"))
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                };
                let shown = tabs.of_session(session).is_some_and(|open| {
                    open.shown.load(Ordering::SeqCst)
                        && Some(open.session_shown().as_str()) == session
                });
                if shown && let Some(jpeg) = params.get("data").and_then(Value::as_str) {
                    screen.frame(jpeg, meta("deviceWidth"), meta("deviceHeight"));
                }
                let id = params.get("sessionId").cloned().unwrap_or(Value::Null);
                Some(("Page.screencastFrameAck", json!({ "sessionId": id })))
            }
            Some("Page.frameNavigated") if params.pointer("/frame/parentId").is_none() => {
                let open = tabs.of_session(session);
                if let Some(open) = &open {
                    let mut chooser = open.chooser.lock().expect("unpoisoned");
                    let gone = chooser.as_ref().is_some_and(|chooser| {
                        chooser.get("session").and_then(Value::as_str) == session
                    });
                    if gone {
                        *chooser = None;
                        if open.shown.load(Ordering::SeqCst) {
                            screen.update(json!({ "picker": null }));
                        }
                    }
                }
                let page = open.filter(|open| Some(open.session.as_str()) == session);
                if let Some(open) = &page
                    && let Some(loader) = params.pointer("/frame/loaderId").and_then(Value::as_str)
                {
                    open.loader.send_replace(Some(loader.to_owned()));
                }
                if !outside_checked
                    && let Some(open) = &page
                    && params.pointer("/frame/secureContextType") == Some(&json!("Secure"))
                {
                    outside_checked = true;
                    let cdp = Arc::clone(&cdp);
                    let page = open.session.clone();
                    tokio::spawn(async move {
                        if let Ok(outside) = in_world(&cdp, &page, OUTSIDE_SIGN_IN).await
                            && outside.as_array().is_some_and(|names| !names.is_empty())
                        {
                            eprintln!(
                                "dotori: this browser still offers {outside}, which can ask outside the page"
                            );
                        }
                    });
                }
                let shown = tabs.of_session(session).is_some_and(|open| {
                    open.shown.load(Ordering::SeqCst)
                        && Some(open.session_shown().as_str()) == session
                });
                if shown && let Some(url) = params.pointer("/frame/url").and_then(Value::as_str) {
                    screen.update(json!({ "url": url }));
                }
                None
            }
            Some("Fetch.authRequired") => {
                let challenge = params.get("authChallenge").cloned().unwrap_or(Value::Null);
                let id = {
                    let mut waiting = logins.lock().expect("unpoisoned");
                    let id = waiting.ask(
                        Arc::clone(&cdp),
                        params.get("requestId").cloned().unwrap_or(Value::Null),
                        session.map(str::to_owned),
                        challenge
                            .get("origin")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        challenge.get("realm").cloned().unwrap_or(Value::Null),
                    );
                    screen.update(json!({ "login": waiting.shown() }));
                    id
                };
                let screen = Arc::clone(&screen);
                let logins = Arc::clone(&logins);
                tokio::spawn(async move {
                    time::sleep(AUTH_WAIT).await;
                    let lapsed = {
                        let mut waiting = logins.lock().expect("unpoisoned");
                        let lapsed = waiting.take(id);
                        if lapsed.is_some() {
                            screen.update(json!({ "login": waiting.shown() }));
                        }
                        lapsed
                    };
                    if let Some(lapsed) = lapsed {
                        let _ = answer_auth(&lapsed, None).await;
                    }
                });
                None
            }
            Some("Fetch.requestPaused") => {
                let id = params.get("requestId").cloned().unwrap_or(Value::Null);
                let url = params
                    .pointer("/request/url")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let secret = !hidden
                    .lock()
                    .expect("unpoisoned")
                    .found_in_address(url)
                    .is_empty();
                if secret && let Some(open) = tabs.of_session(session) {
                    open.mark_current(|marks, current| {
                        marks.stopped.insert(current);
                    });
                }
                Some(match document_allowed(url) {
                    Ok(()) if secret => (
                        "Fetch.fulfillRequest",
                        json!({ "requestId": id, "responseCode": 204 }),
                    ),
                    Ok(()) => ("Fetch.continueRequest", json!({ "requestId": id })),
                    Err(_) => (
                        "Fetch.failRequest",
                        json!({ "requestId": id, "errorReason": "BlockedByClient" }),
                    ),
                })
            }
            _ => None,
        };
        if let Some((method, params)) = reply {
            let _ = cdp.send(method, params, session).await;
        }
    }
}

fn attached(
    cdp: &Arc<Cdp>,
    screen: &Arc<Screen>,
    tabs: &Arc<Tabs>,
    parent: Option<&str>,
    params: &Value,
    agent: Option<Value>,
) {
    let info = params.get("targetInfo").cloned().unwrap_or(Value::Null);
    let text = |key: &str| info.get(key).and_then(Value::as_str).map(str::to_owned);
    let (Some(attached), Some(target)) = (
        params
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        text("targetId"),
    ) else {
        return;
    };
    if tabs.of_target(&target).is_some() {
        return;
    }
    let kind = text("type");
    let opener = text("openerId").and_then(|opener| tabs.of_target(&opener));
    if kind.as_deref() == Some("page") && opener.is_none() && text("openerId").is_none() {
        tabs.arrived.send_modify(|arrived| {
            arrived.insert(target.clone(), attached);
        });
        let cdp = Arc::clone(cdp);
        let tabs = Arc::clone(tabs);
        tokio::spawn(async move {
            time::sleep(START_WAIT * 2).await;
            if tabs
                .arrived
                .send_if_modified(|arrived| arrived.remove(&target).is_some())
            {
                let _ = cdp
                    .send("Target.closeTarget", json!({ "targetId": target }), None)
                    .await;
            }
        });
        return;
    }
    let owner = match kind.as_deref() {
        Some("page") => opener,
        _ => tabs.of_session(parent),
    };
    if let Some(open) = &owner {
        tabs.join(open, &target, &attached);
        if kind.as_deref() == Some("page") {
            open.mark_current(|marks, current| {
                marks.touched.insert(current);
            });
        }
    }
    let cdp = Arc::clone(cdp);
    let screen = Arc::clone(screen);
    tokio::spawn(async move {
        match (kind.as_deref(), owner) {
            (Some("page"), Some(open)) => {
                if let Err(error) =
                    follow_popup(&cdp, &screen, &open, target, attached, agent.as_ref()).await
                {
                    screen.update(json!({ "error": error }));
                }
            }
            (Some("iframe"), owner) => {
                let guarded = match guard_documents(&cdp, &attached).await {
                    Ok(()) => close_account_choosers(&cdp, &attached).await,
                    failed => failed,
                };
                if let Err(error) = guarded {
                    if let Some(open) = owner {
                        open.mark_current(|marks, current| {
                            marks.touched.insert(current);
                        });
                    }
                    screen.update(json!({ "error": error }));
                    return;
                }
                let _ = cdp
                    .send(
                        "Runtime.runIfWaitingForDebugger",
                        json!({}),
                        Some(&attached),
                    )
                    .await;
            }
            (Some("page"), None) => {
                let _ = cdp
                    .send("Target.closeTarget", json!({ "targetId": target }), None)
                    .await;
            }
            _ => {
                let _ = cdp
                    .send(
                        "Runtime.runIfWaitingForDebugger",
                        json!({}),
                        Some(&attached),
                    )
                    .await;
                let _ = cdp
                    .send(
                        "Target.detachFromTarget",
                        json!({ "sessionId": attached }),
                        None,
                    )
                    .await;
            }
        }
    });
}

async fn node_of(page: &Page<'_>, refs: i64, at: u64) -> Result<i64, String> {
    let found = page
        .send(
            "Runtime.evaluate",
            json!({
                "expression": format!("globalThis.__refs && globalThis.__refs.get({at})"),
                "contextId": refs,
                "returnByValue": false
            }),
        )
        .await?;
    let missing = || format!("[{at}] is not on the page now; read the page again");
    let object = found
        .pointer("/result/objectId")
        .and_then(Value::as_str)
        .ok_or_else(missing)?
        .to_owned();
    let described = page
        .send("DOM.describeNode", json!({ "objectId": object }))
        .await;
    let _ = page
        .send("Runtime.releaseObject", json!({ "objectId": object }))
        .await;
    described?
        .pointer("/node/backendNodeId")
        .and_then(Value::as_i64)
        .ok_or_else(missing)
}

fn frame_url(tree: &Value, frame: &str) -> Option<String> {
    if tree.pointer("/frame/id").and_then(Value::as_str) == Some(frame) {
        return tree
            .pointer("/frame/url")
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
    tree.get("childFrames")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|child| frame_url(child, frame))
}

enum Target {
    Input { node: i64, multiple: bool },
    Other(i64),
}

async fn file_target(page: &Page<'_>, at: u64) -> Result<Target, String> {
    let refs = page.world(false).await?;
    let node = node_of(page, refs, at).await?;
    let object = page.resolve(node, refs).await?;
    let reply = page
        .send(
            "Runtime.callFunctionOn",
            json!({
                "functionDeclaration": UPLOAD_JS,
                "objectId": object,
                "arguments": [{ "value": "control" }],
                "returnByValue": false
            }),
        )
        .await?;
    let Some(control) = reply.pointer("/result/objectId").and_then(Value::as_str) else {
        return Ok(Target::Other(node));
    };
    let described = page
        .send("DOM.describeNode", json!({ "objectId": control }))
        .await;
    let _ = page
        .send("Runtime.releaseObject", json!({ "objectId": control }))
        .await;
    let described = described?;
    let input = described
        .pointer("/node/backendNodeId")
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("[{at}] is not on the page now; read the page again"))?;
    let multiple = described
        .pointer("/node/attributes")
        .and_then(Value::as_array)
        .is_some_and(|attributes| {
            attributes.iter().step_by(2).any(|name| {
                name.as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case("multiple"))
            })
        });
    Ok(Target::Input {
        node: input,
        multiple,
    })
}

fn fits(upload: &Upload, multiple: bool) -> Result<(), String> {
    if upload.files.len() > 1 && !multiple {
        return Err(format!(
            "the page takes one file there, and {} were named, so dotori put no file in",
            upload.files.len()
        ));
    }
    Ok(())
}

async fn point_of(page: &Page<'_>, world: i64, at: u64, node: i64) -> Result<Value, String> {
    let object = page
        .resolve(node, world)
        .await
        .map_err(|_| format!("[{at}] is not on the page now; read the page again"))?;
    let point = page
        .call_in(
            world,
            FILL_JS,
            vec![
                json!({ "value": "at" }),
                json!({ "value": null }),
                json!({ "objectId": object }),
            ],
        )
        .await?;
    if point.get("error").is_some() {
        return Err(format!(
            "[{at}] is not on the page now; read the page again"
        ));
    }
    Ok(point)
}

async fn drop_files(page: &Page<'_>, at: u64, node: i64, files: &[String]) -> Result<(), String> {
    let (frame, _) = page.document().await?;
    let world = fresh_world(page, &frame).await?;
    let point = point_of(page, world, at, node).await?;
    let (x, y) = (
        point.get("x").and_then(Value::as_f64).unwrap_or(0.0),
        point.get("y").and_then(Value::as_f64).unwrap_or(0.0),
    );
    page.pointer(x, y);
    page.call_in(world, UPLOAD_JS, vec![json!({ "value": "watch" })])
        .await?;
    let drag = |kind: &str| {
        json!({
            "type": kind,
            "x": x,
            "y": y,
            "data": { "items": [], "files": files, "dragOperationsMask": ANY_DROP }
        })
    };
    page.send("Input.dispatchDragEvent", drag("dragEnter"))
        .await?;
    page.send("Input.dispatchDragEvent", drag("dragOver"))
        .await?;
    let taken = page
        .call_in(world, UPLOAD_JS, vec![json!({ "value": "taken" })])
        .await?;
    if taken != Value::Bool(true) {
        page.send("Input.dispatchDragEvent", drag("dragCancel"))
            .await?;
        return Err(format!(
            "[{at}] does not take dropped files, so dotori dropped nothing; name the file input or the button that opens the file chooser instead"
        ));
    }
    page.send("Input.dispatchDragEvent", drag("drop")).await?;
    page.settle().await
}

async fn fresh_world(page: &Page<'_>, frame: &str) -> Result<i64, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or(0);
    let made = page
        .send(
            "Page.createIsolatedWorld",
            json!({ "frameId": frame, "worldName": format!("card-{nanos}") }),
        )
        .await?;
    made.get("executionContextId")
        .and_then(Value::as_i64)
        .ok_or_else(|| String::from("the browser made no world for the card"))
}

async fn check_in_world(
    page: &Page<'_>,
    frame: &str,
    id: u64,
    roles: &[(u64, Role)],
    nodes: &[(u64, i64)],
) -> Result<Value, String> {
    let world = fresh_world(page, frame).await?;
    let mut arguments = vec![
        json!({ "value": "check" }),
        json!({ "value": {
            "card": id,
            "roles": roles
                .iter()
                .map(|(at, role)| json!({ "ref": at, "role": role }))
                .collect::<Vec<_>>(),
        } }),
    ];
    for (at, node) in nodes {
        let object = page
            .resolve(*node, world)
            .await
            .map_err(|_| format!("[{at}] is not on the page now; read the page again"))?;
        arguments.push(json!({ "objectId": object }));
    }
    let checked = page.call_in(world, FILL_JS, arguments).await?;
    match checked.get("error").and_then(Value::as_str) {
        Some(error) => Err(format!("{error}. Nothing was shown to the owner.")),
        None => Ok(checked),
    }
}

async fn clear_typed(page: &Page<'_>, card: &Checked, typed: &[i64]) -> Result<(), String> {
    let (frame, loader) = page.document().await?;
    if loader != card.loader {
        return Ok(());
    }
    let cleared = async {
        let world = fresh_world(page, &frame).await?;
        for node in typed {
            if let Ok(object) = page.resolve(*node, world).await {
                page.call_in(
                    world,
                    FILL_JS,
                    vec![
                        json!({ "value": "clear" }),
                        json!({}),
                        json!({ "objectId": object }),
                    ],
                )
                .await?;
            }
        }
        Ok::<(), String>(())
    };
    if cleared.await.is_ok() {
        return Ok(());
    }
    let _ = page
        .send("Page.navigate", json!({ "url": "about:blank" }))
        .await;
    Err(String::from(
        "dotori could not clear what it typed, so it left the page or keeps it closed to code; open it again",
    ))
}

async fn look(page: &Page<'_>) -> Looked {
    let loader = page.document().await.ok().map(|(_, loader)| loader);
    let now = page.evaluate(ASKS_PASSWORD).await.unwrap_or_default();
    let href = now
        .get("href")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Looked {
        origin: Url::parse(&href)
            .ok()
            .map(|url| url.origin().ascii_serialization()),
        href,
        loader,
        asks: now.get("asks").and_then(Value::as_bool),
    }
}

fn after_button(looked: &Looked, loader: &str, url: &str) -> Login {
    let moved = looked.loader.as_deref().is_some_and(|now| now != loader) || looked.href != url;
    match (looked.asks, moved) {
        (Some(true), true) => Login::Asks,
        (Some(false), true) if looked.origin.as_deref().is_some_and(card::keepable) => Login::Past,
        _ => Login::Stays,
    }
}

fn settled(looked: &Looked, origin: &str) -> Login {
    match looked.asks {
        _ if looked.origin.as_deref() != Some(origin) => Login::Left,
        Some(false) => Login::Past,
        Some(true) => Login::Asks,
        None => Login::Left,
    }
}

async fn other_pages(page: &Page<'_>) -> Result<Vec<String>, String> {
    let targets = page
        .running
        .cdp
        .send("Target.getTargets", json!({}), None)
        .await?;
    let pages: Vec<(&str, Option<&str>)> = targets
        .get("targetInfos")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|target| target.get("type").and_then(Value::as_str) == Some("page"))
        .filter_map(|target| {
            Some((
                target.get("targetId")?.as_str()?,
                target.get("openerId").and_then(Value::as_str),
            ))
        })
        .collect();
    let mut family = vec![page.tab.target.as_str()];
    loop {
        let more: Vec<&str> = pages
            .iter()
            .filter(|(id, opener)| {
                opener.is_some_and(|opener| family.contains(&opener)) && !family.contains(id)
            })
            .map(|(id, _)| *id)
            .collect();
        if more.is_empty() {
            break;
        }
        family.extend(more);
    }
    Ok(family.into_iter().skip(1).map(str::to_owned).collect())
}

async fn changed_nodes(page: &Page<'_>, world: i64) -> Result<Vec<i64>, String> {
    let reply = page
        .send(
            "Runtime.callFunctionOn",
            json!({
                "functionDeclaration": FILL_JS,
                "executionContextId": world,
                "arguments": [{ "value": "changed" }, {}],
                "returnByValue": false
            }),
        )
        .await?;
    let list = reply
        .pointer("/result/objectId")
        .and_then(Value::as_str)
        .ok_or("the page gave no list")?
        .to_owned();
    let properties = page
        .send(
            "Runtime.getProperties",
            json!({ "objectId": list, "ownProperties": true }),
        )
        .await?;
    let mut nodes = Vec::new();
    for property in properties
        .get("result")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let is_index = property
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.parse::<usize>().is_ok());
        let Some(object) = property.pointer("/value/objectId").and_then(Value::as_str) else {
            continue;
        };
        if !is_index {
            continue;
        }
        let described = page
            .send("DOM.describeNode", json!({ "objectId": object }))
            .await?;
        if let Some(node) = described
            .pointer("/node/backendNodeId")
            .and_then(Value::as_i64)
        {
            nodes.push(node);
        }
    }
    let _ = page
        .send("Runtime.releaseObject", json!({ "objectId": list }))
        .await;
    Ok(nodes)
}

fn account_of(
    spec: &FillSpec,
    card: &Checked,
    typed: impl Fn(u64) -> String,
    keep: &card::Keep,
) -> Result<card::Account, String> {
    let (id_field, secret) = spec.login().ok_or("the card is not a login")?;
    let password = typed(secret.at);
    if password.trim().is_empty() {
        return Err(String::from("the owner left the password empty"));
    }
    let id = match id_field {
        Some(field) => Some((Some(field.label.clone()), typed(field.at))),
        None => keep
            .id
            .clone()
            .filter(|id| !id.trim().is_empty())
            .map(|id| (None, id)),
    };
    if id.as_ref().is_some_and(|(_, id)| id.trim().is_empty()) {
        return Err(String::from("the owner left the id empty"));
    }
    Ok(card::Account {
        site: spec.site.clone().unwrap_or_else(|| card.host.clone()),
        origin: card.origin.clone(),
        id_label: id.as_ref().and_then(|(label, _)| label.clone()),
        id: id.map(|(_, id)| id.trim().to_owned()),
        password_label: secret.label.clone(),
        password: Secret::new(password),
        trusted: false,
        page: Some(card.path.clone()),
        kept_ms: 0,
    })
}

async fn answer_auth(
    login: &Challenge<Arc<Cdp>>,
    given: Option<(&str, &str)>,
) -> Result<(), String> {
    let response = match given {
        Some((username, password)) => json!({
            "response": "ProvideCredentials",
            "username": username,
            "password": password,
        }),
        None => json!({ "response": "CancelAuth" }),
    };
    login
        .handle
        .send(
            "Fetch.continueWithAuth",
            json!({ "requestId": login.request, "authChallengeResponse": response }),
            login.session.as_deref(),
        )
        .await
        .map(drop)
}

fn card_start() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX / 2))
        .unwrap_or(0)
        .saturating_mul(1000)
}

/// Whether a page may be loaded from `url`, by the same rule as fetch_url.
pub(crate) fn document_allowed(url: &str) -> Result<(), String> {
    let url = Url::parse(url).map_err(|error| error.to_string())?;
    fetch::allowed(&url)
}

impl BrowserTool {
    async fn act(&self, tab: Tab, arguments: Value) -> Result<String, String> {
        let main = tab == Tab::Main;
        let done = match self.action {
            Action::Fill => self.browser.fill(arguments).await,
            Action::LogIn => self.browser.log_in(&tab, Pick::of(&tab), arguments).await,
            Action::Upload => self.browser.upload(arguments).await,
            Action::Run | Action::Read | Action::Ask => self.drive(tab, arguments).await,
        };
        let told = |text: String| {
            if main {
                self.browser.told_with_news(text)
            } else {
                text
            }
        };
        match done {
            Ok(text) => self.browser.released(&text, &[]).map(told),
            Err(error) => Err(told(
                self.browser
                    .released(&error, &[])
                    .unwrap_or_else(|withheld| withheld),
            )),
        }
    }

    async fn drive(&self, tab: Tab, arguments: Value) -> Result<String, String> {
        if self.action == Action::Ask {
            let reason = arguments
                .get("reason")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|reason| !reason.is_empty())
                .ok_or("`reason` is required")?;
            return Ok(self.browser.ask_owner(reason).await);
        }
        let start = match arguments.get("start_index") {
            None => 0,
            Some(start) => start
                .as_u64()
                .and_then(|start| usize::try_from(start).ok())
                .ok_or("`start_index` must be a whole number from 0")?,
        };
        let open = match (self.action, arguments.get("url")) {
            (Action::Read, Some(url)) => {
                let url = url.as_str().ok_or("`url` is an address")?;
                let url = Url::parse(url).map_err(|error| format!("not a URL: {error}"))?;
                fetch::allowed(&url)?;
                Some(url)
            }
            _ => None,
        };
        let script = match self.action {
            Action::Read | Action::Ask | Action::Fill | Action::LogIn | Action::Upload => None,
            Action::Run => Some(
                arguments
                    .get("code")
                    .and_then(Value::as_str)
                    .ok_or("`code` is required")?,
            ),
        };
        if self
            .browser
            .owner
            .lock()
            .await
            .as_ref()
            .is_some_and(|(held, _)| held.tab == tab)
        {
            return Err(owner_holds());
        }
        if script.is_some() && tab == Tab::Main && self.browser.card_waits() {
            return Err(card_waiting());
        }
        let (running, own) = self.browser.open(&tab).await?;
        let mut held = self.browser.held.subscribe();
        let _acting = tokio::select! {
            acting = own.acting.lock() => acting,
            _ = held.wait_for(|held| held.as_ref() == Some(&tab)) => return Err(owner_holds()),
        };
        self.browser.show(&running, &own, false).await;
        let page = Page {
            running: &running,
            tab: &own,
        };
        if open.is_none() {
            self.browser.locked_here(&page).await?;
        }
        if tab == Tab::Main {
            self.browser.settle_pending(&page).await;
        }
        self.browser.working(true);
        let mut stored = self.browser.stored_secrets(&page).await;
        let before = self.browser.origin_of_page(&page).await;
        let said = match (&script, &open) {
            (None, None) => Ok(String::new()),
            (None, Some(url)) => match self.browser.close_others(&page).await {
                Ok(_) => page.go(url.as_str()).await.map(|()| String::new()),
                Err(error) => Err(error),
            },
            (Some(code), _) => {
                let driver = Driver {
                    page: Page {
                        running: &running,
                        tab: &own,
                    },
                };
                let home = Native {
                    kind: "page",
                    data: Value::Null,
                };
                let ran = time::timeout(RUN_WAIT, script::engine::run(code, &driver, home)).await;
                match ran {
                    Ok(Ok(outcome)) => Ok(said(&outcome)),
                    Ok(Err(error)) => Err(error),
                    Err(_) => page.document().await.and_then(|(_, loader)| {
                        page.mark(loader);
                        Err(format!(
                            "the code did not finish within {} seconds",
                            RUN_WAIT.as_secs()
                        ))
                    }),
                }
            }
        };
        let shown = match page.guard().await {
            Ok(()) => page.snapshot().await,
            Err(error) => Err(error),
        };
        stored.extend(self.browser.stored_secrets(&page).await);
        let locked = self.browser.locked_here(&page).await;
        let site = self.browser.origin_of_page(&page).await;
        let broken = !running.cdp.open();
        self.browser.working(false);
        match &shown {
            Err(_) if broken => self.browser.forget().await,
            Err(error) if error.contains("not found") => {
                running.tabs.gone(&own.target);
                let _ = running
                    .cdp
                    .send(
                        "Target.closeTarget",
                        json!({ "targetId": own.target }),
                        None,
                    )
                    .await;
            }
            _ => {}
        }
        let header = match (&self.browser.config.skills, &site) {
            (Some(folder), Some(site)) => skills::header(folder, site),
            _ => None,
        };
        let crossed = crossed(before.as_deref(), site.as_deref());
        let tool = self.name();
        let step = Footing {
            browser: &self.browser,
            origin: site.as_deref(),
            tool: tool.as_str(),
            input: script
                .filter(|_| !crossed)
                .map(str::to_owned)
                .or_else(|| open.as_ref().map(Url::to_string)),
            stored: &stored,
            skilled: header.is_some(),
        };
        if let Err(error) = locked {
            step.leave(false, None);
            return Err(error);
        }
        let whole = [&said, &shown]
            .map(|part| part.as_ref().map_or_else(String::as_str, String::as_str))
            .concat();
        if let Err(error) = self.browser.released(&whole, &stored) {
            step.leave(false, None);
            return Err(error);
        }
        let shown = shown.map(|shown| fetch::window(&shown, start, SHOWN));
        let shown = match chooser(&own) {
            Some(open) => shown.map(|shown| format!("{}\n\n{shown}", chooser_note(&open))),
            None => shown,
        };
        let page_only = shown.clone();
        let told = match (said, shown) {
            (Ok(said), Ok(shown)) => Ok(format!("{said}{shown}")),
            (Err(error), Ok(shown)) => Err(format!("{error}\n\nThe page now:\n{shown}")),
            (Err(error), Err(page)) => Err(format!("{error}\n\nThe page cannot be shown: {page}")),
            (Ok(said), Err(page)) => Err(format!("{said}{page}")),
        };
        let (ok, result) = recorded(crossed, &told, &page_only);
        step.leave(ok, Some(result));
        let head = |text: String| match &header {
            Some(header) => format!("{header}\n\n{text}"),
            None => text,
        };
        told.map(head).map_err(head)
    }
}

fn chooser(open: &OpenTab) -> Option<Value> {
    open.chooser.lock().expect("unpoisoned").clone()
}

fn chooser_note(open: &Value) -> &'static str {
    if open.get("multiple").and_then(Value::as_bool) == Some(true) {
        "The page has a file chooser open and waits for files. upload_files puts them in, once the owner allows it."
    } else {
        "The page has a file chooser open and waits for a file. upload_files puts it in, once the owner allows it."
    }
}

fn crossed(before: Option<&str>, after: Option<&str>) -> bool {
    before.is_some_and(|before| after != Some(before))
}

fn recorded<'a>(
    crossed: bool,
    told: &'a Result<String, String>,
    page_only: &'a Result<String, String>,
) -> (bool, &'a str) {
    let chosen = if crossed { page_only } else { told };
    match chosen {
        Ok(text) => (true, text.as_str()),
        Err(text) => (false, text.as_str()),
    }
}

struct Footing<'a> {
    browser: &'a Browser,
    origin: Option<&'a str>,
    tool: &'a str,
    input: Option<String>,
    stored: &'a [Kept],
    skilled: bool,
}

impl Footing<'_> {
    fn leave(self, ok: bool, result: Option<&str>) {
        let Some(origin) = self.origin else {
            return;
        };
        let hidden = self
            .browser
            .hidden
            .lock()
            .expect("unpoisoned")
            .with(self.stored);
        let input = self.input.filter(|input| {
            hidden.found_in(input).is_empty() && hidden.found_in_address(input).is_empty()
        });
        self.browser.leave(&Footprint {
            origin: origin.to_owned(),
            at_ms: trail::now_ms(),
            tool: self.tool.to_owned(),
            input,
            ok,
            result: result.map(trail::clipped),
            skilled: self.skilled,
        });
    }
}

fn said(outcome: &script::value::Outcome) -> String {
    let mut said = String::new();
    for line in &outcome.logs {
        said.push_str(line);
        said.push('\n');
    }
    if let Some(value) = &outcome.value {
        said.push_str("Returned: ");
        said.push_str(value);
        said.push('\n');
    }
    if !said.is_empty() {
        said.push_str("\n---\n");
    }
    said
}

/// One page of the browser, for the tools and for scripts.
pub(crate) struct Page<'a> {
    running: &'a Running,
    tab: &'a OpenTab,
}

impl Page<'_> {
    /// Shows the chat window where the agent points, when it shows this tab.
    pub(crate) fn pointer(&self, x: f64, y: f64) {
        if self.tab.shown.load(Ordering::SeqCst) {
            self.running.screen.pointer(x, y);
        }
    }

    pub(crate) async fn send(&self, method: &str, params: Value) -> Result<Value, String> {
        self.running
            .cdp
            .send(method, params, Some(&self.tab.session))
            .await
    }

    async fn world(&self, fresh: bool) -> Result<i64, String> {
        let mut world = self.tab.world.lock().await;
        if let Some(context) = *world
            && !fresh
        {
            return Ok(context);
        }
        let made = self
            .send(
                "Page.createIsolatedWorld",
                json!({ "frameId": self.tab.frame, "worldName": WORLD }),
            )
            .await?;
        let context = made
            .get("executionContextId")
            .and_then(Value::as_i64)
            .ok_or("the browser made no world for dotori's scripts")?;
        *world = Some(context);
        Ok(context)
    }

    pub(crate) async fn evaluate(&self, expression: &str) -> Result<Value, String> {
        self.evaluate_in(expression, true).await
    }

    /// Runs the model's code once in dotori's world, never again in a world made after the
    /// page moved on.
    pub(crate) async fn evaluate_once(&self, expression: &str) -> Result<Value, String> {
        self.evaluate_in(expression, false).await
    }

    async fn evaluate_in(&self, expression: &str, retry: bool) -> Result<Value, String> {
        let mut fresh = false;
        let reply = loop {
            let context = self.world(fresh).await?;
            let sent = self
                .send(
                    "Runtime.evaluate",
                    json!({
                        "expression": expression,
                        "returnByValue": true,
                        "awaitPromise": true,
                        "contextId": context
                    }),
                )
                .await;
            match sent {
                Err(error) if retry && !fresh && error.contains("context") => fresh = true,
                sent => break sent?,
            }
        };
        if let Some(details) = reply.get("exceptionDetails") {
            let shown = details
                .pointer("/exception/description")
                .or_else(|| details.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("the page script failed");
            return Err(shown.to_owned());
        }
        Ok(reply
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    pub(crate) async fn go(&self, url: &str) -> Result<(), String> {
        let reply = self.send("Page.navigate", json!({ "url": url })).await?;
        if let Some(error) = reply.get("errorText").and_then(Value::as_str) {
            return Err(format!("could not open {url}: {error}"));
        }
        self.settle().await
    }

    pub(crate) async fn settle(&self) -> Result<(), String> {
        time::sleep(SETTLE).await;
        self.loaded().await;
        Ok(())
    }

    async fn loaded(&self) {
        let ready = async {
            loop {
                if self
                    .evaluate("document.readyState")
                    .await
                    .ok()
                    .as_ref()
                    .and_then(Value::as_str)
                    == Some("complete")
                {
                    return;
                }
                time::sleep(POLL).await;
            }
        };
        let _ = time::timeout(LOAD_WAIT, ready).await;
    }

    async fn left(&self, loader: &str, wait: Duration) -> bool {
        let mut shown = self.tab.loader.subscribe();
        let gone = shown.wait_for(|now| now.as_deref().is_some_and(|now| now != loader));
        time::timeout(wait, gone)
            .await
            .is_ok_and(|seen| seen.is_ok())
    }

    pub(crate) async fn guard(&self) -> Result<(), String> {
        let at = self.evaluate("location.href").await?;
        let at = at.as_str().unwrap_or_default();
        if at == "about:blank" || at.starts_with("data:") {
            return Ok(());
        }
        let refused = match Url::parse(at) {
            Ok(url) => fetch::allowed(&url).err(),
            Err(error) => Some(error.to_string()),
        };
        let Some(refused) = refused else {
            return Ok(());
        };
        let _ = self
            .send("Page.navigate", json!({ "url": "about:blank" }))
            .await;
        Err(format!(
            "the page went to {at}, which is refused: {refused}"
        ))
    }

    /// The main frame and the loader id of the document it shows now.
    pub(crate) async fn document(&self) -> Result<(String, String), String> {
        let tree = self.send("Page.getFrameTree", json!({})).await?;
        let text = |key: &str| {
            tree.pointer(&format!("/frameTree/frame/{key}"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| String::from("the page has no frame"))
        };
        Ok((text("id")?, text("loaderId")?))
    }

    /// Marks the document shown now as one the model's code ran in, before and after the model's
    /// code runs in it. A document dotori typed the owner's words into takes no model code at all.
    pub(crate) async fn touch(&self) -> Result<(), String> {
        let loader = self.unsealed().await?;
        self.mark(loader);
        Ok(())
    }

    fn mark(&self, loader: String) {
        self.tab
            .marks
            .lock()
            .expect("unpoisoned")
            .touched
            .insert(loader);
    }

    /// Refuses the model's actions on a document dotori typed the owner's words into. Clicks,
    /// keys and reads leave no code behind, so they do not mark the document.
    pub(crate) async fn unsealed(&self) -> Result<String, String> {
        let (_, loader) = self.document().await?;
        if self.marked(&loader).sealed {
            return Err(sealed());
        }
        Ok(loader)
    }

    fn marked(&self, loader: &str) -> Marked {
        let marks = self.tab.marks.lock().expect("unpoisoned");
        Marked {
            touched: marks.touched.contains(loader),
            sealed: marks.sealed.contains(loader),
            stopped: marks.stopped.contains(loader),
        }
    }

    async fn press_at(&self, point: &Value) -> Result<(), String> {
        let x = point.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let y = point.get("y").and_then(Value::as_f64).unwrap_or(0.0);
        self.pointer(x, y);
        self.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y }),
        )
        .await?;
        for kind in ["mousePressed", "mouseReleased"] {
            self.send(
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 }),
            )
            .await?;
        }
        Ok(())
    }

    async fn resolve(&self, node: i64, context: i64) -> Result<String, String> {
        let resolved = self
            .send(
                "DOM.resolveNode",
                json!({ "backendNodeId": node, "executionContextId": context }),
            )
            .await?;
        resolved
            .pointer("/object/objectId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| String::from("the element is gone"))
    }

    async fn call_in(
        &self,
        context: i64,
        function: &str,
        arguments: Vec<Value>,
    ) -> Result<Value, String> {
        let reply = self
            .send(
                "Runtime.callFunctionOn",
                json!({
                    "functionDeclaration": function,
                    "executionContextId": context,
                    "arguments": arguments,
                    "returnByValue": true,
                    "awaitPromise": true
                }),
            )
            .await?;
        if let Some(details) = reply.get("exceptionDetails") {
            let shown = details
                .pointer("/exception/description")
                .or_else(|| details.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("the page script failed");
            return Err(shown.to_owned());
        }
        Ok(reply
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    async fn read(&self, fresh: bool) -> Result<Value, String> {
        let (_, loader) = self.document().await?;
        let typed = self
            .tab
            .marks
            .lock()
            .expect("unpoisoned")
            .typed
            .get(&loader)
            .cloned()
            .unwrap_or_default();
        let context = self.world(fresh).await?;
        let mut arguments = Vec::new();
        for node in typed {
            if let Ok(object) = self.resolve(node, context).await {
                arguments.push(json!({ "objectId": object }));
            }
        }
        self.call_in(context, SNAPSHOT, arguments).await
    }

    pub(crate) async fn snapshot(&self) -> Result<String, String> {
        let mut tries = 0;
        loop {
            match self.read(tries > 0).await {
                Ok(Value::String(text)) => return Ok(text),
                Ok(_) => return Err(String::from("the page could not be read")),
                Err(error) if tries < 2 && error.contains("context") => {
                    tries += 1;
                    self.settle().await?;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

impl Tool for BrowserTool {
    fn name(&self) -> ToolName {
        ToolName::own(match self.action {
            Action::Run => RUN,
            Action::Read => READ,
            Action::Ask => ASK,
            Action::Fill => FILL,
            Action::LogIn => FILL_LOGIN,
            Action::Upload => UPLOAD,
        })
    }

    fn description(&self) -> &str {
        match self.action {
            Action::Run => {
                "Runs Playwright JavaScript in your browser, the one browser every PC of the owner and \
                 every sub-session shares, with the owner's logins. `page` is ready to use, and \
                 `ref=N` in a locator picks element [N] of the last page read. A locator that matches several elements is refused. What console.log prints and \
                 what the code returns come first in the result, then the page as read_page shows it."
            }
            Action::Read => {
                "Returns the page now open in your browser, the one browser every PC of the owner and \
                 every sub-session shares, with interactive elements as [n]. With \
                 `url`, opens that address first. Read a page with fetch_url first; open it here only \
                 when fetch_url cannot show it, such as a page behind a login or one that needs \
                 clicks or scripts."
            }
            Action::Ask => {
                "Asks the owner, through a card in the chat window, to take the browser over and do \
                 something themselves. It is the last resort, for what no other tool can do, such as \
                 passing a picture check. To log in, use fill_login with an account the vault keeps, \
                 or ask_owner_to_fill to show the owner the page's login fields; when one refuses, do \
                 what its reason says before you hand the browser over. Returns at once; when the \
                 owner hands the browser back, that arrives on the `decision` channel."
            }
            Action::Fill => {
                "Shows the owner a card in the chat window to fill fields of the page open in your \
                 browser, such as a login, a one-time code or a password reset, and to press its \
                 button or one of its links. Only on an https page that no evaluate of yours ran on since \
                 it loaded; clicks and typing are fine. Name its elements by their \
                 [n]; a secret field must be a password field. You cannot put values in the card, \
                 and what the owner types goes to the page, never to you. On a login card (one \
                 password field and at most one id field) the owner may choose to keep the account \
                 in the vault for fill_login. A site that asks for the id and the password on two \
                 screens gets a card for each: on the password card the owner gives the id to \
                 keep it under, filled in with the id from the card before on the same origin. \
                 The card itself tells the owner what happens to what they type, such as that \
                 you never see a password or that a code is not kept, so leave that out of \
                 `title` and `hint`. The owner answers in \
                 the chat window on any of their PCs, not on Telegram, Slack or Discord; when they \
                 talk to you there, ask them to do it on a PC. You learn which button or link they \
                 pressed, which fields were filled, and the page after."
            }
            Action::LogIn => {
                "Logs in to the page open in your browser with the account the vault keeps for its \
                 origin: the id and password fields you name by their [n] are filled and `submit` is \
                 pressed. Unless the owner said not to ask again for this site, the owner is asked \
                 first, in the chat window and in the room they asked you from, and picks the \
                 account when the site has several. On a page that asks for the id alone, leave out \
                 `password`: the kept id is typed and `submit` pressed without asking, when the site \
                 keeps one account or you name it with `account`; on the password page that follows, \
                 call fill_login again with that `account`. Only on the origin the account was kept \
                 for, and you never see the password. Same page rules as ask_owner_to_fill. Fails \
                 when the vault keeps no account for the page. Your browser holds no passkey and \
                 turns every passkey request down at once, so when a site asks for one, choose its \
                 other way to sign in, such as a password."
            }
            Action::Upload => {
                "Puts files of the PC that holds your browser into the page open there, as an upload. \
                 The owner sees the files and `site` on a card and allows each call first. Give \
                 the files' full paths, such as those the owner attached, and `site`, the host in \
                 the page's URL; nothing goes in when the page is then on another host or not on \
                 https. With `ref`, the files go to that file input, or to the file chooser that \
                 pressing that button opens; with `drop`, they are dropped on that area as from the \
                 desktop. Without `ref`, they go to the file chooser the page has open. Files go \
                 into a page only this way."
            }
        }
    }

    fn input_schema(&self) -> Value {
        let start = json!({ "type": "integer", "minimum": 0, "description": "Character of the page to start from." });
        match self.action {
            Action::Run => json!({
                "type": "object",
                "properties": {
                    "code": { "type": "string", "description": "The JavaScript to run, such as `await page.goto('https://example.com'); return await page.title();`." },
                    "start_index": start
                },
                "required": ["code"]
            }),
            Action::Read => json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "An address to open first." },
                    "start_index": start
                }
            }),
            Action::Ask => json!({
                "type": "object",
                "properties": { "reason": { "type": "string", "description": "What the owner should do, such as `Pass the picture check`." } },
                "required": ["reason"]
            }),
            Action::Fill => {
                let named = json!({
                    "type": "object",
                    "properties": {
                        "ref": { "type": "integer", "description": "The element's [n] in read_page." },
                        "label": { "type": "string", "description": "What the card calls it, in Korean." }
                    },
                    "required": ["ref", "label"]
                });
                json!({
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "The card's title, such as `쿠팡 로그인`." },
                        "hint": {
                            "type": "string",
                            "description": "One short line under the title on what to fill or do, \
                                such as `휴대폰으로 받은 인증번호를 적어 주세요`. Not who sees the \
                                values or whether they are kept: the card says that itself."
                        },
                        "site": { "type": "string", "description": "The name the owner knows the site by, such as `쿠팡`, kept with the account. The page's host stands in without it." },
                        "fields": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "ref": { "type": "integer" },
                                    "label": { "type": "string" },
                                    "kind": { "type": "string", "enum": ["text", "secret", "code"], "description": "secret for a password, code for a one-time code that is never kept." }
                                },
                                "required": ["ref", "label", "kind"]
                            }
                        },
                        "checks": { "type": "array", "items": named, "description": "Checkboxes the owner may tick, such as `로그인 상태 유지`." },
                        "submit": named,
                        "links": { "type": "array", "items": named, "description": "Links the owner may press instead, such as `비밀번호 찾기`." }
                    },
                    "required": ["title", "fields", "submit"]
                })
            }
            Action::LogIn => json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "description": "The [n] of the id field, when the page shows one." },
                    "password": { "type": "integer", "description": "The [n] of the password field. Leave it out on a page that asks for the id alone." },
                    "submit": { "type": "integer", "description": "The [n] of the button that logs in." },
                    "account": { "type": "string", "description": "The id of the kept account to log in with, when the site has several and the owner named one, or the id typed on the page before." }
                },
                "required": ["submit"]
            }),
            Action::Upload => json!({
                "type": "object",
                "properties": {
                    "files": { "type": "array", "items": { "type": "string" }, "description": "The full paths of the files, on the PC that holds the browser." },
                    "site": { "type": "string", "description": "The host of the page, such as `drive.google.com`." },
                    "ref": { "type": "integer", "description": "The [n] in read_page of a file input, of the button that opens the file chooser, or with `drop` of the drop area." },
                    "drop": { "type": "boolean", "description": "Drop the files on `ref` instead of choosing them through it." }
                },
                "required": ["files", "site"]
            }),
        }
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        self.call_in(Tab::Main, arguments)
    }

    fn call_in(&self, tab: Tab, arguments: Value) -> ToolFuture<'_> {
        Box::pin(self.act(tab, arguments))
    }
}

async fn in_world(cdp: &Cdp, session: &str, expression: &str) -> Result<Value, String> {
    let tree = cdp
        .send("Page.getFrameTree", json!({}), Some(session))
        .await?;
    let frame = tree
        .pointer("/frameTree/frame/id")
        .and_then(Value::as_str)
        .ok_or("the page has no frame")?;
    let world = cdp
        .send(
            "Page.createIsolatedWorld",
            json!({ "frameId": frame, "worldName": WORLD }),
            Some(session),
        )
        .await?;
    let context = world
        .get("executionContextId")
        .and_then(Value::as_i64)
        .ok_or("the browser made no world for dotori's scripts")?;
    let reply = cdp
        .send(
            "Runtime.evaluate",
            json!({ "expression": expression, "returnByValue": true, "contextId": context }),
            Some(session),
        )
        .await?;
    Ok(reply
        .pointer("/result/value")
        .cloned()
        .unwrap_or(Value::Null))
}

async fn guard_documents(cdp: &Cdp, session: &str) -> Result<(), String> {
    cdp.send(
        "Fetch.enable",
        json!({
            "patterns": [{ "resourceType": "Document", "requestStage": "Request" }],
            "handleAuthRequests": true,
        }),
        Some(session),
    )
    .await?;
    cdp.send(
        "Target.setAutoAttach",
        json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
        Some(session),
    )
    .await?;
    Ok(())
}

const OUTSIDE_SIGN_IN: &str =
    "['IdentityCredential', 'DigitalCredential'].filter((name) => name in globalThis)";

async fn close_account_choosers(cdp: &Cdp, session: &str) -> Result<(), String> {
    cdp.send(
        "FedCm.enable",
        json!({ "disableRejectionDelay": true }),
        Some(session),
    )
    .await?;
    Ok(())
}

async fn keep_sign_in_in_page(cdp: &Cdp, session: &str) -> Result<(), String> {
    close_account_choosers(cdp, session).await?;
    cdp.send(
        "WebAuthn.enable",
        json!({ "enableUI": false }),
        Some(session),
    )
    .await?;
    cdp.send(
        "WebAuthn.addVirtualAuthenticator",
        json!({ "options": {
            "protocol": "ctap2",
            "ctap2Version": "ctap2_1",
            "transport": "usb",
            "hasResidentKey": true,
            "hasUserVerification": true,
            "isUserConsenting": false,
        } }),
        Some(session),
    )
    .await?;
    Ok(())
}

async fn follow_popup(
    cdp: &Arc<Cdp>,
    screen: &Screen,
    open: &OpenTab,
    target: String,
    session: String,
    agent: Option<&Value>,
) -> Result<(), String> {
    let page = |method: &'static str, params: Value| cdp.send(method, params, Some(&session));
    guard_documents(cdp, &session).await?;
    keep_sign_in_in_page(cdp, &session).await?;
    page("Runtime.runIfWaitingForDebugger", json!({})).await?;
    if let Some(agent) = agent {
        page("Emulation.setUserAgentOverride", agent.clone()).await?;
    }
    page("Page.enable", json!({})).await?;
    page(
        "Page.setInterceptFileChooserDialog",
        json!({ "enabled": true }),
    )
    .await?;
    *open.popup.lock().expect("unpoisoned") = Some((target, session.clone()));
    open.chooser.lock().expect("unpoisoned").take();
    if !open.shown.load(Ordering::SeqCst) {
        return Ok(());
    }
    screen.update(json!({ "popup": true, "picker": null }));
    if let Some(fit) = screen.fit() {
        page("Emulation.setDeviceMetricsOverride", metrics(fit)).await?;
    }
    if screen.watched() {
        let _ = cdp
            .send("Page.stopScreencast", json!({}), Some(&open.session))
            .await;
        page("Page.startScreencast", screencast(screen.fit())).await?;
    }
    Ok(())
}

const PICKABLE: &str = "(x, y) => {
  const el = document.elementFromPoint(x, y);
  const select = el && el.closest('select');
  if (select && !select.disabled) {
    select.focus();
    return { kind: 'select', multiple: select.multiple, selected: select.selectedIndex,
      options: Array.from(select.options).map((o) => ({ label: o.label || o.text, disabled: o.disabled })) };
  }
  const input = el && el.closest('input');
  if (input && !input.disabled && ['date', 'time', 'datetime-local', 'month', 'week', 'color'].includes(input.type)) {
    input.focus();
    return { kind: 'value', type: input.type, value: input.value };
  }
  return null;
}";

const CHOOSE: &str = "(x, y, chosen) => {
  const el = document.elementFromPoint(x, y);
  const select = el && el.closest('select');
  const input = el && el.closest('input');
  if (select && typeof chosen === 'number') select.selectedIndex = chosen;
  else if (input && typeof chosen === 'string') input.value = chosen;
  else return false;
  const target = select || input;
  target.dispatchEvent(new Event('input', { bubbles: true }));
  target.dispatchEvent(new Event('change', { bubbles: true }));
  return true;
}";

fn screencast(fit: Option<Fit>) -> Value {
    let (width, height) = fit.map_or((WIDTH, HEIGHT), |fit| {
        (
            (f64::from(fit.width) * fit.scale).round() as u32,
            (f64::from(fit.height) * fit.scale).round() as u32,
        )
    });
    json!({ "format": "jpeg", "quality": 70, "maxWidth": width, "maxHeight": height, "everyNthFrame": 1 })
}

fn metrics(fit: Fit) -> Value {
    json!({ "width": fit.width, "height": fit.height, "deviceScaleFactor": fit.scale, "mobile": false })
}

/// The DevTools input event for what a chat window sent while the owner holds the browser.
pub(crate) fn owner_event(input: &Value) -> Option<(&'static str, Value)> {
    let number = |name: &str| input.get(name).and_then(Value::as_f64).unwrap_or(0.0);
    let modifiers = input.get("modifiers").and_then(Value::as_i64).unwrap_or(0);
    match input.get("kind").and_then(Value::as_str)? {
        "mouse" => {
            let kind = match input.get("event").and_then(Value::as_str)? {
                "move" => "mouseMoved",
                "down" => "mousePressed",
                "up" => "mouseReleased",
                _ => return None,
            };
            let button = input
                .get("button")
                .and_then(Value::as_str)
                .unwrap_or("none");
            Some((
                "Input.dispatchMouseEvent",
                json!({
                    "type": kind,
                    "x": number("x"),
                    "y": number("y"),
                    "button": button,
                    "clickCount": number("clicks").max(if kind == "mouseMoved" { 0.0 } else { 1.0 }),
                    "modifiers": modifiers
                }),
            ))
        }
        "wheel" => Some((
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseWheel",
                "x": number("x"),
                "y": number("y"),
                "deltaX": number("dx"),
                "deltaY": number("dy"),
                "modifiers": modifiers
            }),
        )),
        "key" => {
            let key = input.get("key").and_then(Value::as_str)?;
            let text = input
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let kind = match (input.get("event").and_then(Value::as_str)?, text.is_empty()) {
                ("down", true) => "rawKeyDown",
                ("down", false) => "keyDown",
                ("up", _) => "keyUp",
                _ => return None,
            };
            let mut event = json!({
                "type": kind,
                "key": key,
                "windowsVirtualKeyCode": number("code"),
                "modifiers": modifiers
            });
            if kind == "keyDown" {
                event["text"] = json!(text);
            }
            let command = match key.to_ascii_lowercase().as_str() {
                "a" => Some("selectAll"),
                "c" => Some("copy"),
                "x" => Some("cut"),
                "z" if modifiers & 8 != 0 => Some("redo"),
                "z" => Some("undo"),
                "y" => Some("redo"),
                _ => None,
            };
            if kind == "rawKeyDown"
                && modifiers & (2 | 4) != 0
                && let Some(command) = command
            {
                event["commands"] = json!([command]);
            }
            Some(("Input.dispatchKeyEvent", event))
        }
        "text" => Some((
            "Input.insertText",
            json!({ "text": input.get("text").and_then(Value::as_str)? }),
        )),
        "compose" => {
            let text = input.get("text").and_then(Value::as_str)?;
            let end = text.encode_utf16().count();
            Some((
                "Input.imeSetComposition",
                json!({ "text": text, "selectionStart": end, "selectionEnd": end }),
            ))
        }
        _ => None,
    }
}

fn devtools_command(executable: &Path) -> Command {
    if cfg!(windows) {
        let mut command = Command::from(dotori_native::command(executable));
        command
            .arg("--remote-debugging-port=0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        return command;
    }
    let mut command = Command::from(dotori_native::command("/bin/sh"));
    command
        .arg("-c")
        .arg(PIPED)
        .arg(executable)
        .arg("--remote-debugging-pipe")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

async fn devtools(child: &mut Child) -> Result<Cdp, String> {
    if let (Some(to), Some(from)) = (child.stdin.take(), child.stdout.take()) {
        return Ok(Cdp::pipe(from, to));
    }
    let stderr = child.stderr.take().ok_or("the browser has no output")?;
    let mut lines = BufReader::new(stderr).lines();
    let url = time::timeout(START_WAIT, async {
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(url) = line.strip_prefix("DevTools listening on ") {
                return Some(url.trim().to_owned());
            }
        }
        None
    })
    .await
    .map_err(|_| String::from("the browser did not start in time"))?
    .ok_or("the browser ended at once; is its profile open in another window?")?;
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    Cdp::connect(&url).await
}

fn text_at(value: &Value, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("the browser gave no {key}"))
}

fn root() -> bool {
    cfg!(target_os = "linux")
        && std::fs::read_to_string("/proc/self/status").is_ok_and(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("Uid:"))
                .and_then(|ids| ids.split_whitespace().next())
                == Some("0")
        })
}

fn ticket_of(arguments: &Value) -> Value {
    arguments
        .get("ticket")
        .and_then(Value::as_u64)
        .map_or(Value::Null, Value::from)
}

#[cfg(test)]
#[path = "browser.test.rs"]
mod tests;
