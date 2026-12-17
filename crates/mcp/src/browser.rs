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
use crate::card::Accounts;
use crate::card::Answer;
use crate::card::Carried;
use crate::card::Hidden;
use crate::card::Kept;
use crate::cdp::Cdp;
use crate::chrome;
use crate::fetch;
use crate::installed;
use crate::playwright::Driver;
use crate::screen::Ask;
use crate::screen::Fit;
use crate::screen::Screen;
use crate::script;
use crate::script::value::Native;
use crate::skills;
use crate::trail;
use crate::trail::Footprint;
use crate::trail::Trail;
use events::watch;
use fill::card_start;
use fill::look;
use fill::settled;
use page::Page;
use page::guard_documents;
use page::keep_sign_in_in_page;

const START_WAIT: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_millis(400);
const POLL: Duration = Duration::from_millis(200);
const FILL_JS: &str = include_str!("browser/fill.js");
const SHOWN: usize = 20_000;
const CLOSE_WAIT: Duration = Duration::from_secs(10);
const RUN_WAIT: Duration = Duration::from_secs(100);
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const PIPED: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#;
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
const PENDING_WAIT: Duration = Duration::from_secs(10 * 60);
const LOGINS_EVERY: Duration = Duration::from_secs(60);
const TAB_IDLE: Duration = Duration::from_secs(10 * 60);
const MOST_TABS: usize = 6;

fn touched() -> String {
    Told::happened("code ran on this page since it loaded, so dotori shows no card and fills nothing on it")
        .next("Load it again with read_page and its `url`, then call this again without running evaluate on it first.")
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

fn owner_holds() -> String {
    Told::happened("the owner is using the browser now")
        .next("When you asked them to with ask_owner_in_browser, their handing it back arrives on the `decision` channel: go on then.")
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

struct Pending {
    accounts: Arc<dyn Accounts>,
    account: card::Account,
    origin: String,
    at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Login {
    Past,
    Asks,
    Left,
    Stays,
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

mod events;
mod files;
mod fill;
mod owner;
pub(crate) mod page;

#[cfg(test)]
#[path = "browser.test.rs"]
mod tests;
