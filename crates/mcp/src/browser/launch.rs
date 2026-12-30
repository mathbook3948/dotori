//! Starting the browser with its profile, opening a tab for each run, and closing tabs left idle.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::Value;
use serde_json::json;
use tokio::sync::Mutex;
use tokio::time;

use crate::Tab;
use crate::cdp::Cdp;
use crate::downloads;
use crate::intranet::OwnerNamed;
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
use super::bound::Sites;
use super::events::watch;
use super::fit_in;
use super::install::Install;
use super::install::Kind;
use super::install::needs_chrome;
use super::install::profile_for;
use super::install::set_preferences;
use super::page::guard_documents;
use super::page::keep_sign_in_in_page;
use super::page::refuse_account_requests;
use super::profile;
use super::profile::Claim;
use super::profile::Said;
use super::screencast;
use super::tabs::OpenTab;
use super::tabs::Tabs;

pub(crate) struct Running {
    pub(super) child: Mutex<Process>,
    pub(super) cdp: Arc<Cdp>,
    pub(super) watcher: tokio::task::JoinHandle<()>,
    pub(super) screen: Arc<Screen>,
    pub(super) tabs: Arc<Tabs>,
    pub(super) opening: Mutex<()>,
    pub(super) agent: Option<Value>,
    pub(super) named: Option<Arc<dyn OwnerNamed>>,
    pub(super) _claim: Arc<Claim>,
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
            .send(
                "Target.createTarget",
                json!({ "url": "about:blank", "newWindow": true, "width": WIDTH, "height": HEIGHT }),
                None,
            )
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
    let _ = page(
        "Network.enableDeviceBoundSessions",
        json!({ "enable": true }),
    )
    .await;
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

/// Takes in the newer copy of another PC's logins, if there is one. Cookies of the sites in
/// `here`, whose logins are bound to this PC, and of the sites that stayed on the other PC are
/// left as they are. Every other cookie this browser has gives way to the copy's.
pub(super) async fn take_logins(
    cdp: &Cdp,
    logins: &dyn Logins,
    bound: &super::bound::Bound,
    here: &Sites,
) -> bool {
    let Some(theirs) = logins.newer() else {
        return false;
    };
    let ours = match cdp.send("Storage.getCookies", json!({}), None).await {
        Ok(ours) => ours,
        Err(error) => {
            eprintln!("dotori: the logins from another PC were not taken: {error}");
            return false;
        }
    };
    let stay = here.clone().with(&theirs.stayed);
    let mut refused = 0;
    let gone = ours
        .get("cookies")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|cookie| !stay.hold_cookie(cookie))
        .map(expired);
    let come = theirs
        .cookies
        .expose()
        .iter()
        .filter(|cookie| !here.hold_cookie(cookie))
        .map(settable);
    for cookie in gone.chain(come) {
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
    bound.keep_stayed(&theirs.stayed, theirs.cookies.expose());
    if let Err(error) = logins.taken(theirs.at) {
        eprintln!("dotori: the logins from another PC may be taken again: {error}");
    }
    true
}

fn expired(cookie: &Value) -> Value {
    let mut expired = settable(cookie);
    expired["value"] = json!("");
    expired["expires"] = json!(1);
    expired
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

#[cfg(not(windows))]
pub(super) type Process = tokio::process::Child;

#[cfg(not(windows))]
pub(super) fn start(
    executable: &Path,
    args: Vec<OsString>,
    hidden: &[String],
) -> std::io::Result<(Process, Cdp, Said)> {
    use std::process::Stdio;

    use tokio::io::AsyncBufReadExt;
    const PIPED: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#;

    let mut command = tokio::process::Command::from(dotori_native::command("/bin/sh"));
    command
        .arg("-c")
        .arg(PIPED)
        .arg(executable)
        .args(args)
        .arg("--remote-debugging-pipe")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for hidden in hidden {
        command.env_remove(hidden);
    }
    let mut child = dotori_native::spawn_async(&mut command)?;
    let (Some(to), Some(from), Some(errors)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(std::io::Error::other("the browser has no pipe"));
    };
    let said = Said::default();
    let heard = said.clone();
    tokio::spawn(async move {
        let mut lines = tokio::io::BufReader::new(errors).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            heard.push(line);
        }
    });
    Ok((child, Cdp::pipe(from, to), said))
}

#[cfg(windows)]
pub(super) struct Process(dotori_native::PipedChild);

#[cfg(windows)]
impl Process {
    pub(super) fn id(&self) -> Option<u32> {
        Some(self.0.id())
    }

    pub(super) async fn kill(&mut self) -> std::io::Result<()> {
        self.0.kill()?;
        self.wait().await.map(drop)
    }

    pub(super) async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            time::sleep(super::POLL).await;
        }
    }
}

#[cfg(windows)]
pub(super) fn start(
    executable: &Path,
    args: Vec<OsString>,
    hidden: &[String],
) -> std::io::Result<(Process, Cdp, Said)> {
    let mut command = dotori_native::command(executable);
    command.args(args).arg("--remote-debugging-pipe");
    for hidden in hidden {
        command.env_remove(hidden);
    }
    let (child, to, from) = dotori_native::spawn_with_pipes(&command, |read, write| {
        OsString::from(format!("--remote-debugging-io-pipes={read},{write}"))
    })?;
    Ok((
        Process(child),
        Cdp::blocking_pipe(from, to),
        Said::default(),
    ))
}

pub(super) fn ended_at_once(
    status: Option<std::process::ExitStatus>,
    said: &[String],
    chrome_helps: bool,
) -> String {
    if root() {
        String::from(
            "the browser cannot run as root: Chrome refuses to start its sandbox then, and dotori \
             never runs it without one; run dotori as your own user",
        )
    } else {
        profile::why_ended(status, said, chrome_helps)
    }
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
        let (running, reused) = {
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
            (
                running
                    .clone()
                    .ok_or_else(|| String::from("the browser is not running"))?,
                alive,
            )
        };
        if reused {
            self.take_newer_logins(&running.cdp).await;
        }
        let open = running.tab(tab).await?;
        running.close_tabs(false).await;
        Ok((running, open))
    }

    pub(super) async fn forget(&self) {
        if let Some(ended) = self.running.lock().await.take() {
            let _ = ended.child.lock().await.kill().await;
        }
    }

    fn claim(&self, profile: &Path) -> Result<Arc<Claim>, String> {
        let mut held = self.claim.lock().expect("unpoisoned");
        if let Some(claim) = held.upgrade().filter(|claim| claim.on(profile)) {
            return Ok(claim);
        }
        let claim = Arc::new(profile::claim(profile)?);
        *held = Arc::downgrade(&claim);
        Ok(claim)
    }

    async fn launch(&self) -> Result<Running, String> {
        let chosen = self.executable()?;
        let profile = profile_for(&self.config.profiles, chosen.kind);
        std::fs::create_dir_all(&profile).map_err(|error| error.to_string())?;
        let claim = self.claim(&profile)?;
        set_preferences(&profile)?;
        self.bound.open(&profile);
        let bound_before = self.bound.sites();
        let mut started = None;
        if let Some(kept) = Agent::kept(&profile) {
            let (mut child, cdp, version) = self.start(&chosen, &profile, Some(&kept)).await?;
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
                let (child, cdp, version) = self.start(&chosen, &profile, agent.as_ref()).await?;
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
            (
                Arc::clone(&tabs),
                Arc::clone(&self.hidden),
                Arc::clone(&self.bound),
            ),
            (agent.clone(), self.config.named.clone()),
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
        main.shown_on(&self.screen, json!({}));
        *self.shown.lock().expect("unpoisoned") = Some(Shown {
            cdp: Arc::clone(&cdp),
            tab: Arc::clone(&main),
        });
        if let Some(fit) = self.screen.fit() {
            fit_in(&cdp, &session, fit).await?;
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
            let _sync = self.sync_logins.lock().await;
            let here = bound_before.with(&self.bound.sites().names());
            if take_logins(&cdp, logins.as_ref(), &self.bound, &here).await {
                self.note_logins_taken();
            }
        }
        Ok(Running {
            child: Mutex::new(child),
            cdp,
            watcher,
            screen: Arc::clone(&self.screen),
            tabs,
            opening: Mutex::new(()),
            agent,
            named: self.config.named.clone(),
            _claim: claim,
        })
    }
}

impl Browser {
    async fn start(
        &self,
        chosen: &Chosen,
        profile: &Path,
        agent: Option<&Agent>,
    ) -> Result<(Process, Arc<Cdp>, Value), String> {
        let executable = &chosen.executable;
        let trying = time::Instant::now();
        loop {
            let mut args = vec![
                format!("--user-data-dir={}", profile.display()),
                format!("--disk-cache-dir={}", profile.join("Cache").display()),
                String::from("--no-first-run"),
                String::from("--no-default-browser-check"),
                String::from("--disable-blink-features=AutomationControlled"),
                String::from("--disable-features=FedCm,WebIdentityDigitalCredentials"),
                format!("--screen-info={{0,0 {SCREEN_WIDTH}x{SCREEN_HEIGHT}}}"),
            ];
            if let Some(agent) = agent {
                args.push(format!("--user-agent={}", agent.agent));
            }
            args.extend([
                String::from("about:blank"),
                String::from("--headless=new"),
                format!("--window-size={WIDTH},{HEIGHT}"),
            ]);
            let args = args.into_iter().map(OsString::from).collect();
            profile::clear(profile).await;
            let (mut child, cdp, said) = start(executable, args, &self.config.hidden_env)
                .map_err(|error| format!("cannot start {}: {error}", executable.display()))?;
            profile::keep_started(profile, child.id());
            let cdp = Arc::new(cdp);
            let started =
                time::timeout(START_WAIT, cdp.send("Browser.getVersion", json!({}), None))
                    .await
                    .map_err(|_| String::from("the browser did not start in time"))?;
            match started {
                Ok(version) => {
                    profile::started(profile);
                    return Ok((child, cdp, version));
                }
                Err(error) => {
                    let Ok(ended) = time::timeout(SETTLE, child.wait()).await else {
                        return Err(error);
                    };
                    if trying.elapsed() > CLOSE_WAIT {
                        time::sleep(POLL).await;
                        let said = said.lines();
                        let chrome_helps = chosen.kind == Kind::Testing && needs_chrome();
                        let why = ended_at_once(ended.ok(), &said, chrome_helps);
                        profile::keep_failure(profile, &why, &said);
                        *self.install.lock().expect("unpoisoned") = Install::Failed(why.clone());
                        return Err(why);
                    }
                }
            }
        }
    }

    async fn learn(&self, chosen: &Chosen, profile: &Path) -> Result<Agent, String> {
        let (mut child, cdp, version) = self.start(chosen, profile, None).await?;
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

pub(super) async fn first_page(cdp: &Cdp) -> Result<String, String> {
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

pub(super) async fn end(child: &mut Process, cdp: &Cdp) {
    let _ = cdp.send("Browser.close", json!({}), None).await;
    if time::timeout(CLOSE_WAIT, child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
}

pub(super) fn text_at(value: &Value, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("the browser gave no {key}"))
}
