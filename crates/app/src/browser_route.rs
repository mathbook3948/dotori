//! Sends the main session's browser tool calls, and those of the sub-sessions running here, to the
//! PC that holds the browser, so the owner's logins live in one browser. Other tools run here.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_core::BoxFuture;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::browser::CARD_WAIT;
use dotori_mcp::browser::OWNER_TOOLS;
use dotori_mcp::browser::WAITS_FOR_OWNER;
use dotori_mcp::daemon_channel::Browse;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time;

use crate::main_session::Linked;

pub(crate) const BROWSER_JOB: &str = "browser";
const ANSWER_WAIT: Duration = Duration::from_secs(150);

type Waiting = HashMap<u64, (String, oneshot::Sender<Result<String, String>>)>;
/// Whether the PC with this key runs a delegated job now, as the record shows.
pub(crate) type RunsJob = Arc<dyn Fn(String) -> BoxFuture<'static, bool> + Send + Sync>;
const SUB_SESSION: &str = "sub_session";

enum Where<'a> {
    Here,
    Elsewhere(&'a Linked, String),
    Nowhere,
}

/// The shared tools as the main session sees them, with browser calls sent where the browser is.
pub(crate) struct BrowserRoute {
    local: Arc<dyn Toolbox>,
    owner: Arc<dyn Toolbox>,
    linked: OnceLock<Linked>,
    runs_job: OnceLock<RunsJob>,
    waiting: Mutex<Waiting>,
    next: AtomicU64,
    running: Mutex<HashMap<(String, u64), tokio::task::AbortHandle>>,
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
    pub(crate) fn new(local: Arc<dyn Toolbox>, owner: Arc<dyn Toolbox>) -> Arc<Self> {
        Arc::new(Self {
            local,
            owner,
            linked: OnceLock::new(),
            runs_job: OnceLock::new(),
            waiting: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            running: Mutex::new(HashMap::new()),
        })
    }

    /// The browser tools only the main session has, sent where the browser is like the others.
    pub(crate) fn owner_route(self: &Arc<Self>) -> Arc<dyn Toolbox> {
        Arc::new(OwnerRoute {
            route: Arc::clone(self),
        })
    }

    fn here(&self, call: ToolCall) -> BoxFuture<'_, Result<String, ToolError>> {
        if OWNER_TOOLS.contains(&call.name.as_str()) {
            self.owner.run(call)
        } else {
            self.local.run(call)
        }
    }

    async fn routed(&self, call: ToolCall) -> Result<String, ToolError> {
        match self.browser_pc(&call.name) {
            Where::Here => self.here(call).await,
            Where::Elsewhere(linked, pc) => self.elsewhere(linked, &pc, call, false).await,
            Where::Nowhere => Err(ToolError {
                detail: String::from(
                    "no PC holds the browser right now; try again in a few seconds",
                ),
            }),
        }
    }

    /// Starts sending browser calls to other PCs once this PC is linked with them, and takes the
    /// calls of another PC's sub-session while `runs_job` says that PC runs a delegated job.
    pub(crate) fn link(&self, linked: Linked, runs_job: RunsJob) {
        let _ = self.linked.set(linked);
        let _ = self.runs_job.set(runs_job);
    }

    /// Sends a browser call a sub-session here made, through this PC's MCP server, to the PC
    /// that holds the browser. The MCP server runs the call itself while this PC holds it, so a
    /// call that finds the browser here has crossed a move and is tried again.
    pub(crate) async fn for_sub_session(&self, browse: Browse) -> Result<String, String> {
        let name = browse.name.as_str();
        if !dotori_mcp::browser::TOOLS.contains(&name) || OWNER_TOOLS.contains(&name) {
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
                .elsewhere(linked, &pc, call, true)
                .await
                .map_err(|error| error.detail),
            Where::Nowhere => Err(String::from(
                "no PC holds the browser right now; try again in a few seconds",
            )),
        }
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
        sub_session: bool,
    ) -> Result<String, ToolError> {
        let wait = if WAITS_FOR_OWNER.contains(&call.name.as_str()) {
            CARD_WAIT + ANSWER_WAIT
        } else {
            ANSWER_WAIT
        };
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
            }),
        );
        let failed = |detail: String| ToolError { detail };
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
                    result.map_err(failed)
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
        let result = if !dotori_mcp::browser::TOOLS.contains(&name) {
            Err(String::from("only browser tools are run for another PC"))
        } else if sub_session && OWNER_TOOLS.contains(&name) {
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
            self.here(call).await.map_err(|error| error.detail)
        };
        let reply = match result {
            Ok(result) => json!({ "kind": "tool_result", "id": id, "result": result }),
            Err(error) => json!({ "kind": "tool_result", "id": id, "error": error }),
        };
        linked.hub.send(&heard.public_key, reply);
    }
}

impl Toolbox for BrowserRoute {
    fn specs(&self) -> Vec<ToolSpec> {
        self.local.specs()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<String, ToolError>> {
        if OWNER_TOOLS.contains(&call.name.as_str()) {
            return Box::pin(async move {
                Err(ToolError {
                    detail: format!("`{}` is not one of these tools", call.name),
                })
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

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<String, ToolError>> {
        if !OWNER_TOOLS.contains(&call.name.as_str()) {
            return Box::pin(async move {
                Err(ToolError {
                    detail: format!("`{}` is not one of these tools", call.name),
                })
            });
        }
        Box::pin(self.route.routed(call))
    }
}

/// Tells the MCP server here whether this PC holds `job` now.
pub(crate) fn write_job(jobs: &std::path::Path, job: &str, holds: bool) {
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().expect("unpoisoned");
    let mut all = std::fs::read_to_string(jobs)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Map<String, Value>>(&text).ok())
        .unwrap_or_default();
    all.insert(job.to_owned(), Value::Bool(holds));
    let text = Value::Object(all).to_string();
    let draft = jobs.with_extension("json.new");
    let written = std::fs::write(&draft, text).and_then(|()| std::fs::rename(&draft, jobs));
    if let Err(error) = written {
        eprintln!("dotori: {}: {error}", jobs.display());
    }
}

#[cfg(test)]
#[path = "browser_route.test.rs"]
mod tests;
