use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use bound::Bound;
use dotori_core::clock::now_ms;
use dotori_core::tool::Told;
use dotori_secret::Secret;
use fill::card_start;
use fill::look;
use fill::settled;
use install::Install;
use install::fetch;
use install::start;
use launch::Running;
use launch::take_logins;
use page::Page;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tabs::OpenTab;
use tokio::sync::Mutex;
use tokio::sync::Notify;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio::time;

use crate::Tab;
use crate::auth::Challenge;
use crate::auth::Challenges;
use crate::card;
use crate::card::Accounts;
use crate::card::Answer;
use crate::card::Carried;
use crate::card::Hidden;
use crate::card::Kept;
use crate::cdp::Cdp;
use crate::intranet::OwnerNamed;
use crate::screen::Ask;
use crate::screen::Fit;
use crate::screen::Screen;
use crate::skills;
use crate::trail::Footprint;
use crate::trail::Trail;

pub(crate) use install::Chosen;
pub use install::INSTALL_CHROME;
pub(crate) use install::Kind;
pub use install::automatic;
pub use install::needs_chrome;
pub use screenshot::SCREENSHOT;
pub use screenshot::ScreenshotTool;
pub use tool::BrowserTool;

const START_WAIT: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_millis(400);
const POLL: Duration = Duration::from_millis(200);
const FILL_JS: &str = include_str!("browser/fill.js");
const SHOWN: usize = 20_000;
const CLOSE_WAIT: Duration = Duration::from_secs(10);
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const SCREEN_WIDTH: u32 = 1920;
const SCREEN_HEIGHT: u32 = 1080;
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
    /// What the owner named themselves, which opens a site inside their network. Without it none
    /// opens.
    pub named: Option<Arc<dyn OwnerNamed>>,
    /// The skills folder, whose skill for a site is named in front of what a page shows.
    pub skills: Option<PathBuf>,
    /// Where each call, and the owner's taking over the browser, leaves a footprint.
    pub trail: Option<Arc<dyn Trail>>,
    /// The work folder, whose `downloads` folder takes what pages download. Without it the
    /// browser downloads nothing.
    pub work: Option<PathBuf>,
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
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LoginCopy {
    pub at: i64,
    pub cookies: Secret<Vec<Value>>,
    /// The sites whose cookies are not in the copy, as their logins are bound to the PC that
    /// made it. A browser that takes the copy keeps its own cookies for them.
    #[serde(default)]
    pub stayed: Vec<String>,
}

impl PartialEq for LoginCopy {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at
            && self.cookies.expose() == other.cookies.expose()
            && self.stayed == other.stayed
    }
}

/// How many sites have logins bound to this PC's browser profile, read without starting a browser.
pub fn bound_count(executable: Option<&Path>, downloads: &Path, profiles: &Path) -> usize {
    bound::sites_in(&install::profile(executable, downloads, profiles)).len()
}

/// One browser shared by every browser tool. It starts on first use and starts again if it died.
pub struct Browser {
    config: BrowserConfig,
    install: Arc<std::sync::Mutex<Install>>,
    running: Mutex<Option<Arc<Running>>>,
    claim: std::sync::Mutex<std::sync::Weak<profile::Claim>>,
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
    bound: Arc<Bound>,
    sync_logins: Mutex<()>,
    logins_dirty: Arc<Notify>,
    logins_taken: AtomicU64,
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
        let logins_dirty = Arc::new(Notify::new());
        let browser = Arc::new(Self {
            config,
            install,
            running: Mutex::new(None),
            claim: std::sync::Mutex::default(),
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
            bound: Arc::new(Bound::notifying(Arc::clone(&logins_dirty))),
            sync_logins: Mutex::new(()),
            logins_dirty,
            logins_taken: AtomicU64::new(0),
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
                Ok(_) => card::kept_now(&pending.account.site),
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
            let page = Page::new(&running, &open);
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

    pub(super) fn note_login_change(&self) {
        self.logins_dirty.notify_one();
    }

    pub(super) fn note_logins_taken(&self) {
        self.logins_taken.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) async fn take_newer_logins(&self, cdp: &Cdp) {
        let Some(logins) = &self.config.logins else {
            return;
        };
        let _sync = self.sync_logins.lock().await;
        if take_logins(cdp, logins.as_ref(), &self.bound, &self.bound.sites()).await {
            self.note_logins_taken();
        }
    }

    /// Writes the open browser's cookies for the owner's other PCs every so often and right after
    /// a login or bound-session change, while this PC holds the browser. A browser that is not
    /// open is not started for it.
    pub async fn share_logins(self: Arc<Self>, holds: impl Fn() -> bool) {
        let Some(logins) = self.config.logins.clone() else {
            return;
        };
        let mut every = time::interval(LOGINS_EVERY);
        let mut written: Option<(Vec<Value>, Vec<String>)> = None;
        let mut seen_taken = self.logins_taken.load(Ordering::SeqCst);
        loop {
            tokio::select! {
                _ = every.tick() => {}
                () = self.logins_dirty.notified() => {}
            }
            if !holds() {
                written = None;
                continue;
            }
            let cdp = match self.running.lock().await.as_deref() {
                Some(running) if running.cdp.open() => Arc::clone(&running.cdp),
                _ => {
                    written = None;
                    continue;
                }
            };
            let _sync = self.sync_logins.lock().await;
            if take_logins(&cdp, logins.as_ref(), &self.bound, &self.bound.sites()).await {
                self.note_logins_taken();
            }
            let current_taken = self.logins_taken.load(Ordering::SeqCst);
            if current_taken != seen_taken {
                seen_taken = current_taken;
                written = None;
            }
            let Ok(reply) = cdp.send("Storage.getCookies", json!({}), None).await else {
                continue;
            };
            let here = self.bound.sites();
            let cookies: Vec<Value> = reply
                .get("cookies")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter(|cookie| !here.hold_cookie(cookie))
                .cloned()
                .collect();
            let stayed = self.bound.stayed_for(&cookies);
            let now = (cookies, stayed);
            if written.as_ref() == Some(&now) {
                continue;
            }
            let copy = LoginCopy {
                at: now_ms(),
                cookies: Secret::new(now.0.clone()),
                stayed: now.1.clone(),
            };
            match logins.keep_ours(&copy) {
                Ok(()) => written = Some(now),
                Err(error) => eprintln!("dotori: the browser's logins were not kept: {error}"),
            }
        }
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
    let mut family = vec![page.tab.own.target.as_str()];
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
    let kept: Vec<String> = page
        .kept()
        .iter()
        .map(|window| window.target.clone())
        .collect();
    Ok(family
        .into_iter()
        .filter(|id| !kept.iter().any(|kept| kept == id))
        .map(str::to_owned)
        .collect())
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

fn screencast(fit: Option<Fit>) -> Value {
    let (width, height) = fit.map_or((WIDTH, HEIGHT), |fit| {
        (
            (f64::from(fit.width) * fit.scale).round() as u32,
            (f64::from(fit.height) * fit.scale).round() as u32,
        )
    });
    json!({ "format": "jpeg", "quality": 70, "maxWidth": width, "maxHeight": height, "everyNthFrame": 1 })
}

async fn fit_in(cdp: &Cdp, session: &str, fit: Fit) -> Result<(), String> {
    let width = page::in_world(cdp, session, "innerWidth")
        .await?
        .as_f64()
        .filter(|width| *width > 0.0)
        .unwrap_or(f64::from(WIDTH));
    let (height, ratio) = fit.over(width);
    cdp.send(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": 0,
            "height": height,
            "deviceScaleFactor": ratio,
            "mobile": false,
            "screenWidth": (width.round() as u32).max(SCREEN_WIDTH),
            "screenHeight": height.max(SCREEN_HEIGHT),
        }),
        Some(session),
    )
    .await
    .map(drop)
}

mod agent;
mod bound;
mod dialogs;
mod documents;
mod events;
mod files;
mod fill;
mod install;
mod launch;
mod owner;
pub(crate) mod page;
mod profile;
mod screenshot;
mod tabs;
mod tool;

#[cfg(test)]
#[path = "browser.test.rs"]
mod tests;
