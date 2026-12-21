//! Starting the browser with its profile, opening a tab for each run, and closing tabs left idle.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::BufReader;
use tokio::process::Child;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time;

use crate::Tab;
use crate::cdp::Cdp;
use crate::downloads;
use crate::screen::Screen;

use super::Browser;
use super::CLOSE_WAIT;
use super::Chosen;
use super::HEIGHT;
use super::Logins;
use super::MOST_TABS;
use super::POLL;
use super::SCREEN_HEIGHT;
use super::SCREEN_WIDTH;
use super::SETTLE;
use super::START_WAIT;
use super::Shown;
use super::TAB_IDLE;
use super::WIDTH;
use super::agent::Agent;
use super::agent::read_hints;
use super::agent::version_of;
use super::events::watch;
use super::install::profile_for;
use super::install::set_preferences;
use super::metrics;
use super::page::guard_documents;
use super::page::keep_sign_in_in_page;
use super::page::refuse_account_requests;
use super::screencast;
use super::tabs::OpenTab;
use super::tabs::Tabs;

const PIPED: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#;

pub(crate) struct Running {
    pub(super) child: Mutex<Child>,
    pub(super) cdp: Arc<Cdp>,
    pub(super) watcher: tokio::task::JoinHandle<()>,
    pub(super) screen: Arc<Screen>,
    pub(super) tabs: Arc<Tabs>,
    pub(super) opening: Mutex<()>,
    pub(super) agent: Option<Value>,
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
                Some(&open.own.session),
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
            self.tabs.gone(&each.own.target);
            let _ = self
                .cdp
                .send(
                    "Target.closeTarget",
                    json!({ "targetId": each.own.target }),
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
    refuse_account_requests(cdp, session).await?;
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

pub(super) async fn take_logins(cdp: &Cdp, logins: &dyn Logins) {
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
    .ok_or_else(ended_at_once)?;
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    Cdp::connect(&url).await
}

fn ended_at_once() -> String {
    String::from(if root() {
        "the browser cannot run as root: Chrome refuses to start its sandbox then, and dotori \
         never runs it without one; run dotori as your own user"
    } else {
        "the browser ended at once; is its profile open in another window?"
    })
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

impl Browser {
    pub(super) async fn open(&self, tab: &Tab) -> Result<(Arc<Running>, Arc<OpenTab>), String> {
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

    pub(super) async fn forget(&self) {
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
        let profile = profile_for(&self.config.profiles, chosen.kind);
        std::fs::create_dir_all(&profile).map_err(|error| error.to_string())?;
        self.close_left_over(&profile).await;
        set_preferences(&profile)?;
        let mut started = None;
        if let Some(kept) = Agent::kept(&profile) {
            let (mut child, cdp, version) = self
                .start(&chosen.executable, &profile, Some(&kept))
                .await?;
            if version_of(&version) == Some(kept.version.as_str()) {
                started = Some((child, cdp, version, Some(kept)));
            } else {
                end(&mut child, &cdp).await;
            }
        }
        let (child, cdp, version, agent) = match started {
            Some(started) => started,
            None => {
                Agent::forget(&profile);
                let agent = match self.learn(&chosen, &profile).await {
                    Ok(learned) => Some(learned),
                    Err(error) => {
                        eprintln!("dotori: the browser's own user agent was not read: {error}");
                        None
                    }
                };
                let (child, cdp, version) = self
                    .start(&chosen.executable, &profile, agent.as_ref())
                    .await?;
                (child, cdp, version, agent)
            }
        };
        let agent = agent.map(|agent| agent.overriding()).or_else(|| {
            version
                .get("userAgent")
                .and_then(Value::as_str)
                .filter(|agent| agent.contains("HeadlessChrome"))
                .map(plain_agent)
        });
        for network in ["local-network", "loopback-network"] {
            cdp.send(
                "Browser.setPermission",
                json!({ "permission": { "name": network }, "setting": "denied" }),
                None,
            )
            .await
            .map_err(|error| {
                format!("this browser cannot keep pages away from this PC and its network; update it ({error})")
            })?;
        }
        let saving = match self.config.work.as_deref().map(downloads::folder) {
            Some(Ok(folder)) => json!({
                "behavior": "allowAndName",
                "downloadPath": folder,
                "eventsEnabled": true,
            }),
            _ => json!({ "behavior": "deny" }),
        };
        cdp.send("Browser.setDownloadBehavior", saving, None)
            .await?;
        let target = first_page(&cdp).await?;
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
            self.held.subscribe(),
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

impl Browser {
    async fn start(
        &self,
        executable: &Path,
        profile: &Path,
        agent: Option<&Agent>,
    ) -> Result<(Child, Arc<Cdp>, Value), String> {
        let trying = time::Instant::now();
        loop {
            let mut command = devtools_command(executable);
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
                .arg(format!(
                    "--screen-info={{0,0 {SCREEN_WIDTH}x{SCREEN_HEIGHT}}}"
                ));
            if let Some(agent) = agent {
                command.arg(format!("--user-agent={}", agent.agent));
            }
            command.arg("about:blank").kill_on_drop(true);
            command
                .arg("--headless=new")
                .arg(format!("--window-size={WIDTH},{HEIGHT}"));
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
                Ok(version) => return Ok((child, cdp, version)),
                Err(error) => {
                    if time::timeout(SETTLE, child.wait()).await.is_err() {
                        return Err(error);
                    }
                    if trying.elapsed() > CLOSE_WAIT {
                        return Err(ended_at_once());
                    }
                }
            }
        }
    }

    async fn learn(&self, chosen: &Chosen, profile: &Path) -> Result<Agent, String> {
        let (mut child, cdp, version) = self.start(&chosen.executable, profile, None).await?;
        let learned = async {
            let target = first_page(&cdp).await?;
            let attached = cdp
                .send(
                    "Target.attachToTarget",
                    json!({ "targetId": target, "flatten": true }),
                    None,
                )
                .await?;
            let session = text_at(&attached, "sessionId")?;
            let hints = read_hints(&cdp, &session).await?;
            Agent::windowed(chosen.kind, &version, &hints)
        }
        .await;
        end(&mut child, &cdp).await;
        let learned = learned?;
        learned.keep(profile)?;
        Ok(learned)
    }
}

async fn first_page(cdp: &Cdp) -> Result<String, String> {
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
    match existing {
        Some(target) => Ok(target),
        None => text_at(
            &cdp.send("Target.createTarget", json!({ "url": "about:blank" }), None)
                .await?,
            "targetId",
        ),
    }
}

async fn end(child: &mut Child, cdp: &Cdp) {
    let _ = cdp.send("Browser.close", json!({}), None).await;
    if time::timeout(CLOSE_WAIT, child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
}

fn text_at(value: &Value, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("the browser gave no {key}"))
}
