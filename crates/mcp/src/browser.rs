use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::time::Duration;
use std::time::Instant;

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
use page::Page;
use serde_json::Value;
use serde_json::json;
use tabs::OpenTab;
use tokio::sync::Mutex;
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
use crate::cdp::Cdp;
use crate::intranet::OwnerNamed;
use crate::screen::Ask;
use crate::screen::Fit;
use crate::screen::Screen;
use crate::skills;
use crate::trail;
use crate::trail::Footprint;
use crate::trail::Seen;
use crate::trail::Trail;

pub use copied::Copied;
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
/// The tool that puts files of the PC whose browser has the page into it, once the owner
/// allowed it.
pub const UPLOAD: &str = "upload_files";
/// Every browser tool.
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
    /// The port no page opens on any PC, which is where dotori takes the owner's own browser for
    /// the owner.
    pub closed_port: Option<u16>,
    /// Whether the logins here are a copy an older dotori took from another PC.
    pub copied: Option<Arc<dyn Copied>>,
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

    async fn stored_secrets(&self, page: &Page<'_>) -> Vec<Secret<String>> {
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
            .map(|account| account.password)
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

    fn masked(&self, text: &str, stored: &[Secret<String>]) -> String {
        self.hidden
            .lock()
            .expect("unpoisoned")
            .with(stored)
            .masked(text)
    }

    async fn spend_codes(&self, page: &Page<'_>) {
        let shown = page.document().await;
        let mut open = page.running.tabs.documents();
        if let Ok((_, loader)) = shown {
            if let Some(before) = page.window.loader.borrow().as_ref() {
                open.remove(before);
            }
            open.insert(loader);
        }
        self.hidden.lock().expect("unpoisoned").spend_codes(&open);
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
        let left = async {
            let running = self.running.lock().await.clone();
            let running = running.filter(|running| running.cdp.open())?;
            let open = self.shown_tab()?;
            let page = Page::new(&running, &open);
            let origin = page.evaluate("location.origin").await.ok()?;
            let origin = skills::origin_of(origin.as_str()?)?;
            Some((origin, page.asks_login().await))
        };
        if let Ok(Some((origin, shut))) = time::timeout(CLOSE_WAIT, left).await {
            self.leave(&Footprint::owner(&origin, tool));
            if shut {
                self.saw(&origin, Seen::Shut);
            } else if tool == trail::RETURN {
                self.saw(&origin, Seen::LoggedIn);
            }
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

    async fn note(&self, page: &Page<'_>, worked: bool) {
        let Some(origin) = self.origin_of_page(page).await else {
            return;
        };
        if page.asks_login().await {
            self.saw(&origin, Seen::Shut);
        } else if worked {
            self.saw(&origin, Seen::Open);
        }
    }

    fn saw(&self, address: &str, seen: Seen) {
        if let Some(trail) = &self.config.trail
            && let Err(error) = trail.saw(address, now_ms(), seen)
        {
            eprintln!("dotori: how a page stood in the browser was not noted: {error}");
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
mod copied;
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
