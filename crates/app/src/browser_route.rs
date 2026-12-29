//! Sends the main session's browser tool calls, and those of the sub-sessions running here, to the
//! PC that holds the browser, so the owner's logins live in one browser. Other tools run here.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_core::BoxFuture;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::Tab;
use dotori_mcp::browser::FILL_LOGIN;
use dotori_mcp::browser::MAIN_TOOLS;
use dotori_mcp::browser::owner_wait;
use dotori_mcp::daemon_channel::Browse;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time;

use crate::main_session::Linked;
use crate::pc_store::PcStore;

pub(crate) const BROWSER_JOB: &str = "browser";
const ANSWER_WAIT: Duration = Duration::from_secs(150);

type Waiting = HashMap<u64, (String, oneshot::Sender<Result<String, String>>)>;
/// Whether the PC with this key runs a delegated job now, as the record shows.
pub(crate) type RunsJob = Arc<dyn Fn(String) -> BoxFuture<'static, bool> + Send + Sync>;
const SUB_SESSION: &str = "sub_session";
const TAB: &str = "tab";

/// A set of tools of this PC's MCP server, which also run a call in the browser tab of one run.
pub(crate) trait InTab: Toolbox {
    /// Runs `call` in the tab named `tab`, apart from the main session's tab.
    fn run_in(&self, tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>>;
}

enum Caller {
    Main,
    Run(Tab),
    SubSession(Tab),
}

enum Where<'a> {
    Here,
    Elsewhere(&'a Linked, String),
    Nowhere,
}

/// The shared tools as the main session sees them, with browser calls sent where the browser is.
pub(crate) struct BrowserRoute {
    local: Arc<dyn InTab>,
    owner: Arc<dyn InTab>,
    linked: OnceLock<Linked>,
    runs_job: OnceLock<RunsJob>,
    waiting: Mutex<Waiting>,
    next: AtomicU64,
    running: Mutex<HashMap<(String, u64), tokio::task::AbortHandle>>,
    active: Arc<AtomicUsize>,
}

struct InFlight(Arc<AtomicUsize>);

impl InFlight {
    fn start(active: Arc<AtomicUsize>) -> Self {
        active.fetch_add(1, Ordering::SeqCst);
        Self(active)
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Abandoned<'a> {
    linked: &'a Linked,
    pc: &'a str,
    id: u64,
    answered: bool,
}

impl Drop for Abandoned<'_> {
    fn drop(&mut self) {
        if !self.answered {
            self.linked
                .hub
                .send(self.pc, json!({ "kind": "tool_cancel", "id": self.id }));
        }
    }
}

impl BrowserRoute {
    /// The shared tools in `local`, and in `owner` the browser tools only the main session has.
    pub(crate) fn new(local: Arc<dyn InTab>, owner: Arc<dyn InTab>) -> Arc<Self> {
        Arc::new(Self {
            local,
            owner,
            linked: OnceLock::new(),
            runs_job: OnceLock::new(),
            waiting: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            running: Mutex::new(HashMap::new()),
            active: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// Whether this PC is running a browser tool call right now.
    pub(crate) fn busy(&self) -> bool {
        self.active.load(Ordering::SeqCst) > 0
    }

    /// The browser tools only the main session has, sent where the browser is like the others.
    pub(crate) fn owner_route(self: &Arc<Self>) -> Arc<dyn Toolbox> {
        Arc::new(OwnerRoute {
            route: Arc::clone(self),
        })
    }

    fn track_browser(&self, name: &str) -> Option<InFlight> {
        dotori_mcp::browser::TOOLS
            .contains(&name)
            .then(|| InFlight::start(Arc::clone(&self.active)))
    }

    fn here(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let guard = self.track_browser(&call.name);
        let fut = if MAIN_TOOLS.contains(&call.name.as_str()) {
            self.owner.run(call)
        } else {
            self.local.run(call)
        };
        Box::pin(async move {
            let _guard = guard;
            fut.await
        })
    }

    async fn routed(&self, call: ToolCall) -> Result<ToolOutput, ToolError> {
        match self.browser_pc(&call.name) {
            Where::Here => self.here(call).await,
            Where::Elsewhere(linked, pc) => self.elsewhere(linked, &pc, call, Caller::Main).await,
            Where::Nowhere => Err(ToolError::new(String::from(
                "no PC holds the browser right now; try again in a few seconds",
            ))),
        }
    }

    /// Starts sending browser calls to other PCs once this PC is linked with them, and takes the
    /// calls of another PC's sub-session while `runs_job` says that PC runs a delegated job.
    pub(crate) fn link(&self, linked: Linked, runs_job: RunsJob) {
        let _ = self.linked.set(linked);
        let _ = self.runs_job.set(runs_job);
    }

    /// Sends a browser call a sub-session here made, through this PC's MCP server, to the PC
    /// that holds the browser, where it runs in a tab of its run's own. The MCP server runs the
    /// call itself while this PC holds it, so a call that finds the browser here has crossed a
    /// move and is tried again.
    pub(crate) async fn for_sub_session(&self, browse: Browse) -> Result<String, String> {
        let name = browse.name.as_str();
        if !dotori_mcp::browser::TOOLS.contains(&name) || MAIN_TOOLS.contains(&name) {
            return Err(format!("`{name}` is not a browser tool a sub-session has"));
        }
        let call = ToolCall {
            id: ToolCallId::new("sub-session"),
            name: browse.name,
            input: browse.arguments.to_string(),
        };
        match self.browser_pc(&call.name) {
            Where::Here => Err(String::from("the browser just moved to this PC; try again")),
            Where::Elsewhere(linked, pc) => self
                .elsewhere(linked, &pc, call, Caller::SubSession(browse.tab))
                .await
                .map(|output| Told::from(output).text())
                .map_err(|error| Told::from(error).text()),
            Where::Nowhere => Err(String::from(
                "no PC holds the browser right now; try again in a few seconds",
            )),
        }
    }

    /// Runs `call` in the browser tab `tab` apart from the owner's, wherever the browser is, for a
    /// routine's check. Of the tools only the main session has, a run's tab gets `fill_login`
    /// alone, which never asks the owner there.
    pub(crate) async fn in_tab(&self, tab: Tab, call: ToolCall) -> Result<ToolOutput, ToolError> {
        if !a_run_tab_has(&call.name, &tab) {
            return Err(ToolError::new(format!(
                "`{}` is not a tool a run's tab has",
                call.name
            )));
        }
        match (self.browser_pc(&call.name), tab) {
            (Where::Here, Tab::Run(name)) => self.here_in(name, call).await,
            (Where::Here, Tab::Main) => self.here(call).await,
            (Where::Elsewhere(linked, pc), tab) => {
                self.elsewhere(linked, &pc, call, Caller::Run(tab)).await
            }
            (Where::Nowhere, _) => Err(ToolError::new(String::from(
                "no PC holds the browser right now; try again in a few seconds",
            ))),
        }
    }

    fn here_in(&self, tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let guard = self.track_browser(&call.name);
        let fut = if MAIN_TOOLS.contains(&call.name.as_str()) {
            self.owner.run_in(tab, call)
        } else {
            self.local.run_in(tab, call)
        };
        Box::pin(async move {
            let _guard = guard;
            fut.await
        })
    }

    fn browser_pc(&self, name: &str) -> Where<'_> {
        if !dotori_mcp::browser::TOOLS.contains(&name) {
            return Where::Here;
        }
        let Some(linked) = self.linked.get() else {
            return Where::Here;
        };
        match linked
            .keeper
            .watch(BROWSER_JOB)
            .and_then(|holder| holder.borrow().clone())
        {
            Some(holder) if holder == linked.own => Where::Here,
            Some(holder) => Where::Elsewhere(linked, holder),
            None => Where::Nowhere,
        }
    }

    async fn elsewhere(
        &self,
        linked: &Linked,
        pc: &str,
        call: ToolCall,
        caller: Caller,
    ) -> Result<ToolOutput, ToolError> {
        let (tab, sub_session) = match caller {
            Caller::Main => (None, false),
            Caller::Run(tab) => (Some(tab), false),
            Caller::SubSession(tab) => (Some(tab), true),
        };
        let wait = ANSWER_WAIT + owner_wait(&call.name);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.waiting
            .lock()
            .expect("unpoisoned")
            .insert(id, (pc.to_owned(), tx));
        let sent = linked.hub.send(
            pc,
            json!({
                "kind": "tool_call",
                "id": id,
                "name": call.name,
                "input": call.input,
                SUB_SESSION: sub_session,
                TAB: tab,
            }),
        );
        let failed = ToolError::new;
        if !sent {
            self.waiting.lock().expect("unpoisoned").remove(&id);
            return Err(failed(format!(
                "the browser is on {}, which cannot be reached now",
                linked.hub.name_of(pc)
            )));
        }
        let mut abandoned = Abandoned {
            linked,
            pc,
            id,
            answered: false,
        };
        let moved = async {
            let Some(mut holder) = linked.keeper.watch(BROWSER_JOB) else {
                return std::future::pending().await;
            };
            let _ = holder
                .wait_for(|holder| holder.as_deref() != Some(pc))
                .await;
        };
        let answer = tokio::select! {
            answer = time::timeout(wait, rx) => match answer {
                Ok(Ok(result)) => {
                    abandoned.answered = true;
                    result
                        .map(|text| Told::read(&text).into())
                        .map_err(|text| Told::read(&text).into())
                }
                Ok(Err(_)) => Err(failed(String::from("the browser's PC stopped answering"))),
                Err(_) => Err(failed(String::from("the browser's PC did not answer in time"))),
            },
            () = moved => Err(failed(String::from(
                "the browser moved to another PC before it answered; check the page and try again",
            ))),
        };
        self.waiting.lock().expect("unpoisoned").remove(&id);
        answer
    }

    /// Takes a browser call or its answer from another PC. Says whether it was one.
    pub(crate) fn hear(self: &Arc<Self>, heard: &Heard) -> bool {
        match heard.message.get("kind").and_then(Value::as_str) {
            Some("tool_call") => {
                let Some(id) = heard.message.get("id").and_then(Value::as_u64) else {
                    return true;
                };
                let route = Arc::clone(self);
                let call = heard.clone();
                let task = tokio::spawn(async move {
                    let key = (call.public_key.clone(), id);
                    route.answer(call).await;
                    route.running.lock().expect("unpoisoned").remove(&key);
                });
                if !task.is_finished() {
                    self.running
                        .lock()
                        .expect("unpoisoned")
                        .insert((heard.public_key.clone(), id), task.abort_handle());
                }
                true
            }
            Some("tool_cancel") => {
                if let Some(id) = heard.message.get("id").and_then(Value::as_u64)
                    && let Some(task) = self
                        .running
                        .lock()
                        .expect("unpoisoned")
                        .remove(&(heard.public_key.clone(), id))
                {
                    task.abort();
                }
                true
            }
            Some("tool_result") => {
                let Some(id) = heard.message.get("id").and_then(Value::as_u64) else {
                    return true;
                };
                let result = match heard.message.get("error").and_then(Value::as_str) {
                    Some(error) => Err(error.to_owned()),
                    None => Ok(heard
                        .message
                        .get("result")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()),
                };
                let mut waiting = self.waiting.lock().expect("unpoisoned");
                if waiting
                    .get(&id)
                    .is_some_and(|(pc, _)| *pc == heard.public_key)
                    && let Some((_, waiter)) = waiting.remove(&id)
                {
                    let _ = waiter.send(result);
                }
                true
            }
            _ => false,
        }
    }

    async fn runs_job(&self, key: &str) -> bool {
        match self.runs_job.get() {
            Some(runs_job) => runs_job(key.to_owned()).await,
            None => false,
        }
    }

    async fn answer(&self, heard: Heard) {
        let Some(linked) = self.linked.get() else {
            return;
        };
        let message = &heard.message;
        let id = message.get("id").and_then(Value::as_u64).unwrap_or(0);
        let name = message
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let sub_session = message
            .get(SUB_SESSION)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let tab = message
            .get(TAB)
            .cloned()
            .and_then(|tab| serde_json::from_value::<Tab>(tab).ok());
        let result = if !dotori_mcp::browser::TOOLS.contains(&name) {
            Err(String::from("only browser tools are run for another PC"))
        } else if MAIN_TOOLS.contains(&name)
            && (sub_session || tab.as_ref().is_some_and(|tab| !a_run_tab_has(name, tab)))
        {
            Err(format!("`{name}` is the main session's alone"))
        } else if sub_session && !self.runs_job(&heard.public_key).await {
            Err(String::from(
                "only a PC that runs a delegated job may use the browser for a sub-session",
            ))
        } else if !sub_session && linked.main_pc().as_deref() != Some(heard.public_key.as_str()) {
            Err(String::from(
                "only the PC that runs the main session may use the browser",
            ))
        } else if !linked.keeper.holds(BROWSER_JOB) {
            Err(String::from(
                "this PC no longer holds the browser; try again",
            ))
        } else {
            let call = ToolCall {
                id: ToolCallId::new(format!("peer-{id}")),
                name: name.to_owned(),
                input: message
                    .get("input")
                    .and_then(Value::as_str)
                    .unwrap_or("{}")
                    .to_owned(),
            };
            let ran = if sub_session || tab.is_some() {
                match tab.and_then(|tab| peer_tab(&heard.public_key, &tab)) {
                    Some(tab) => self.here_in(tab, call).await,
                    None => Err(ToolError::new(String::from(
                        "the call named no tab a run may have",
                    ))),
                }
            } else {
                self.here(call).await
            };
            ran.map(|output| Told::from(output).text())
                .map_err(|error| Told::from(error).text())
        };
        let reply = match result {
            Ok(result) => json!({ "kind": "tool_result", "id": id, "result": result }),
            Err(error) => json!({ "kind": "tool_result", "id": id, "error": error }),
        };
        linked.hub.send(&heard.public_key, reply);
    }
}

fn a_run_tab_has(name: &str, tab: &Tab) -> bool {
    !MAIN_TOOLS.contains(&name) || (name == FILL_LOGIN && matches!(tab, Tab::Run(_)))
}

fn peer_tab(public_key: &str, tab: &Tab) -> Option<String> {
    let pc: String = public_key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(16)
        .collect();
    let name = match tab {
        Tab::Run(run) => format!("{pc}-{run}"),
        Tab::Main => pc,
    };
    Tab::run(&name).map(|_| name)
}

impl Toolbox for BrowserRoute {
    fn specs(&self) -> Vec<ToolSpec> {
        self.local.specs()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if MAIN_TOOLS.contains(&call.name.as_str()) {
            return Box::pin(async move {
                Err(ToolError::new(format!(
                    "`{}` is not one of these tools",
                    call.name
                )))
            });
        }
        Box::pin(self.routed(call))
    }
}

struct OwnerRoute {
    route: Arc<BrowserRoute>,
}

impl Toolbox for OwnerRoute {
    fn specs(&self) -> Vec<ToolSpec> {
        self.route.owner.specs()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if !MAIN_TOOLS.contains(&call.name.as_str()) {
            return Box::pin(async move {
                Err(ToolError::new(format!(
                    "`{}` is not one of these tools",
                    call.name
                )))
            });
        }
        Box::pin(self.route.routed(call))
    }
}

/// Tells the MCP server here whether this PC holds `job` now.
pub(crate) fn write_job(store: &PcStore, job: &str, holds: bool) {
    if let Err(error) = store.set_job(job, holds) {
        eprintln!("dotori: whether this PC holds the {job} job was not kept: {error}");
    }
}

#[cfg(test)]
#[path = "browser_route.test.rs"]
mod tests;
