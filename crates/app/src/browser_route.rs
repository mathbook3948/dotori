//! Sends each browser tool call of the main session, and of the sub-sessions running here, to the
//! PC whose browser it belongs in, as every PC has a browser with logins of its own. Other tools
//! run here.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::Weak;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_core::BoxFuture;
use dotori_core::clock::now_ms;
use dotori_core::lock::locked;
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
use dotori_mcp::browser::TOOLS;
use dotori_mcp::browser::UPLOAD;
use dotori_mcp::browser::owner_wait;
use dotori_mcp::daemon_channel::Browse;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time;

use crate::main_session::Linked;
use crate::pc_store::Visited;
use crate::pc_tools::PcTools;

pub(crate) use picks::BrowserLinks;
use picks::Picks;
use picks::Site;

mod picks;

const LINK_LOOK: Duration = Duration::from_secs(1);
const LINK_LOST: u32 = 5;
const ANSWER_WAIT: Duration = Duration::from_secs(150);

type Waiting = HashMap<u64, (String, oneshot::Sender<Answered>)>;
/// Whether the PC with this key runs a delegated job now, as the record shows.
pub(crate) type RunsJob = Arc<dyn Fn(String) -> BoxFuture<'static, bool> + Send + Sync>;
const SUB_SESSION: &str = "sub_session";
const TAB: &str = "tab";
const SHUT: &str = "shut";

/// A set of tools of this PC's MCP server, which also run a call in the browser tab of one run.
pub(crate) trait InTab: Toolbox {
    /// Runs `call` in the tab named `tab`, apart from the main session's tab.
    fn run_in(&self, tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>>;
}

#[derive(Debug, PartialEq, Eq)]
struct Answered {
    ran: Result<String, String>,
    shut: bool,
}

enum Caller {
    Main,
    Run(Tab),
    SubSession(Tab),
}

/// The shared tools as the main session sees them, with each browser call sent to the PC whose
/// browser it belongs in.
pub(crate) struct BrowserRoute {
    local: Arc<dyn InTab>,
    owner: Arc<dyn InTab>,
    links: OnceLock<BrowserLinks>,
    picks: Picks,
    runs_job: OnceLock<RunsJob>,
    files: OnceLock<Weak<PcTools>>,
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
    /// The shared tools in `local`, whose browser tools come back here through the daemon, and in
    /// `owner` every browser tool as the browser here runs it.
    pub(crate) fn new(local: Arc<dyn InTab>, owner: Arc<dyn InTab>) -> Arc<Self> {
        Arc::new(Self {
            local,
            owner,
            links: OnceLock::new(),
            picks: Picks::default(),
            runs_job: OnceLock::new(),
            files: OnceLock::new(),
            waiting: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            running: Mutex::new(HashMap::new()),
        })
    }

    /// Brings the files an upload names to the PC whose browser takes them with `files` from now
    /// on. `files` runs calls of other PCs in this browser, so it is not kept alive from here:
    /// the tool server would then outlive dotori's end, which on Windows waits for it.
    pub(crate) fn bring_files_with(&self, files: &Arc<PcTools>) {
        let _ = self.files.set(Arc::downgrade(files));
    }

    async fn with_files(&self, to: Option<&str>, call: ToolCall) -> Result<ToolCall, ToolError> {
        match self.files.get().and_then(Weak::upgrade) {
            Some(files) if call.name == UPLOAD => files.with_files_on(to, call).await,
            _ => Ok(call),
        }
    }

    /// The browser tools only the main session has, sent where the others go.
    pub(crate) fn owner_route(self: &Arc<Self>) -> Arc<dyn Toolbox> {
        Arc::new(OwnerRoute {
            route: Arc::clone(self),
        })
    }

    fn here(
        &self,
        tab: Option<String>,
        call: ToolCall,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let tools = if TOOLS.contains(&call.name.as_str()) {
            &self.owner
        } else {
            &self.local
        };
        match tab {
            Some(tab) => tools.run_in(tab, call),
            None => tools.run(call),
        }
    }

    async fn routed(&self, call: ToolCall, caller: Caller) -> Result<ToolOutput, ToolError> {
        let tab = caller.tab();
        let run = match &tab {
            Tab::Main => None,
            Tab::Run(name) => Some(name.clone()),
        };
        let Some(links) = self
            .links
            .get()
            .filter(|_| TOOLS.contains(&call.name.as_str()))
        else {
            let call = self.with_files(None, call).await?;
            return self.here(run, call).await;
        };
        let picked = self
            .picks
            .pick(links, &tab, &call.input)
            .map_err(|text| ToolError::from(Told::read(&text)))?;
        let linked = &links.linked;
        let call = self.with_files(Some(&picked.pc), call).await?;
        let (ran, shut) = if picked.pc == linked.own {
            let began = now_ms();
            let ran = self.here(run, call).await;
            let shut = shut_here(links, picked.site.as_ref(), began).is_some();
            (ran, shut)
        } else {
            self.elsewhere(linked, &picked.pc, call, caller).await
        };
        let moved = (picked.moved && !linked.others().is_empty()).then(|| {
            format!(
                "This ran in the browser on {}, and calls without an address stay there.",
                linked.hub.name_of(&picked.pc)
            )
        });
        let past = picked
            .site
            .filter(|_| shut)
            .and_then(|site| links.past_login(&tab, &site, &picked.pc));
        let at = match (moved, past) {
            (None, None) => return ran,
            (Some(at), None) | (None, Some(at)) => at,
            (Some(moved), Some(past)) => format!("{moved}\n{past}"),
        };
        ran.map(|output| ToolOutput {
            next: Some(joined(output.next, &at)),
            ..output
        })
        .map_err(|error| ToolError {
            next: Some(joined(error.next, &at)),
            ..error
        })
    }

    /// Starts sending browser calls to other PCs once this PC is linked with them, and takes the
    /// calls of another PC's sub-session while `runs_job` says that PC runs a delegated job.
    pub(crate) fn link(&self, links: BrowserLinks, runs_job: RunsJob) {
        let _ = self.links.set(links);
        let _ = self.runs_job.set(runs_job);
    }

    /// Runs a browser call a coding agent here made through this PC's MCP server, in the tab of
    /// its run, on the PC whose browser it belongs in.
    pub(crate) async fn for_sub_session(&self, browse: Browse) -> Result<String, String> {
        let name = browse.name.as_str();
        if !TOOLS.contains(&name) || !a_run_tab_has(name, &browse.tab) {
            return Err(format!("`{name}` is not a browser tool a sub-session has"));
        }
        let call = ToolCall {
            id: ToolCallId::new("sub-session"),
            name: browse.name,
            input: browse.arguments.to_string(),
        };
        self.routed(call, Caller::SubSession(browse.tab))
            .await
            .map(|output| Told::from(output).text())
            .map_err(|error| Told::from(error).text())
    }

    /// Runs `call` in the browser tab `tab` apart from the owner's, for a routine's check. Of the tools that reach the owner, a run's tab gets `fill_login`
    /// alone, which never asks the owner there.
    pub(crate) async fn in_tab(&self, tab: Tab, call: ToolCall) -> Result<ToolOutput, ToolError> {
        if !a_run_tab_has(&call.name, &tab) {
            return Err(ToolError::new(format!(
                "`{}` is not a tool a run's tab has",
                call.name
            )));
        }
        self.routed(call, Caller::Run(tab)).await
    }

    async fn elsewhere(
        &self,
        linked: &Linked,
        pc: &str,
        call: ToolCall,
        caller: Caller,
    ) -> (Result<ToolOutput, ToolError>, bool) {
        let (tab, sub_session) = match caller {
            Caller::Main => (None, false),
            Caller::Run(tab) => (Some(tab), false),
            Caller::SubSession(tab) => (Some(tab), true),
        };
        let wait = ANSWER_WAIT + owner_wait(&call.name);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        locked(&self.waiting).insert(id, (pc.to_owned(), tx));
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
            locked(&self.waiting).remove(&id);
            return (
                Err(failed(format!(
                    "the browser on {} cannot be reached now",
                    linked.hub.name_of(pc)
                ))),
                false,
            );
        }
        let mut abandoned = Abandoned {
            linked,
            pc,
            id,
            answered: false,
        };
        let lost = async {
            let mut missed = 0;
            while missed < LINK_LOST {
                time::sleep(LINK_LOOK).await;
                let linked = linked.hub.linked().iter().any(|(key, _)| key == pc);
                missed = if linked { 0 } else { missed + 1 };
            }
        };
        let mut shut = false;
        let answer = tokio::select! {
            answer = time::timeout(wait, rx) => match answer {
                Ok(Ok(answered)) => {
                    abandoned.answered = true;
                    shut = answered.shut;
                    answered
                        .ran
                        .map(|text| Told::read(&text).into())
                        .map_err(|text| Told::read(&text).into())
                }
                Ok(Err(_)) => Err(failed(String::from("the browser's PC stopped answering"))),
                Err(_) => Err(failed(String::from("the browser's PC did not answer in time"))),
            },
            () = lost => Err(failed(format!(
                "{} went off before its browser answered; check the page once it is on",
                linked.hub.name_of(pc)
            ))),
        };
        locked(&self.waiting).remove(&id);
        (answer, shut)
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
                    locked(&route.running).remove(&key);
                });
                if !task.is_finished() {
                    locked(&self.running)
                        .insert((heard.public_key.clone(), id), task.abort_handle());
                }
                true
            }
            Some("tool_cancel") => {
                if let Some(id) = heard.message.get("id").and_then(Value::as_u64)
                    && let Some(task) =
                        locked(&self.running).remove(&(heard.public_key.clone(), id))
                {
                    task.abort();
                }
                true
            }
            Some("tool_result") => {
                let Some(id) = heard.message.get("id").and_then(Value::as_u64) else {
                    return true;
                };
                let shut = heard
                    .message
                    .get(SHUT)
                    .cloned()
                    .and_then(|shut| serde_json::from_value::<Visited>(shut).ok());
                if let Some(shut) = &shut
                    && let Some(links) = self.links.get()
                    && let Err(error) = links
                        .store
                        .keep_sites_of(&heard.public_key, std::slice::from_ref(shut))
                {
                    eprintln!("dotori: a login another PC's browser met was not kept: {error}");
                }
                let ran = match heard.message.get("error").and_then(Value::as_str) {
                    Some(error) => Err(error.to_owned()),
                    None => Ok(heard
                        .message
                        .get("result")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()),
                };
                let mut waiting = locked(&self.waiting);
                if waiting
                    .get(&id)
                    .is_some_and(|(pc, _)| *pc == heard.public_key)
                    && let Some((_, waiter)) = waiting.remove(&id)
                {
                    let _ = waiter.send(Answered {
                        ran,
                        shut: shut.is_some(),
                    });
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
        let Some(links) = self.links.get() else {
            return;
        };
        let linked = &links.linked;
        let began = now_ms();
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
        let result = if !TOOLS.contains(&name) {
            Err(String::from("only browser tools are run for another PC"))
        } else if MAIN_TOOLS.contains(&name)
            && tab
                .as_ref()
                .map_or(sub_session, |tab| !a_run_tab_has(name, tab))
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
                    Some(tab) => self.here(Some(tab), call).await,
                    None => Err(ToolError::new(String::from(
                        "the call named no tab a run may have",
                    ))),
                }
            } else {
                self.here(None, call).await
            };
            ran.map(|output| Told::from(output).text())
                .map_err(|error| Told::from(error).text())
        };
        let shut = message
            .get("input")
            .and_then(Value::as_str)
            .and_then(Site::opened_by)
            .and_then(|site| shut_here(links, Some(&site), began));
        let mut reply = match result {
            Ok(result) => json!({ "kind": "tool_result", "id": id, "result": result }),
            Err(error) => json!({ "kind": "tool_result", "id": id, "error": error }),
        };
        if let Some(shut) = shut {
            reply[SHUT] = json!(shut);
        }
        linked.hub.send(&heard.public_key, reply);
    }
}

impl Caller {
    fn tab(&self) -> Tab {
        match self {
            Self::Main => Tab::Main,
            Self::Run(tab) | Self::SubSession(tab) => tab.clone(),
        }
    }
}

fn shut_here(links: &BrowserLinks, site: Option<&Site>, since_ms: i64) -> Option<Visited> {
    let site = site?;
    let at = links
        .store
        .shut_here(&site.name, &site.host, since_ms)
        .ok()??;
    Some(Visited {
        site: site.name.clone(),
        host: site.host.clone(),
        opened_ms: 0,
        logged_in_ms: None,
        shut_ms: Some(at),
    })
}

fn joined(next: Option<String>, more: &str) -> String {
    next.map_or_else(|| more.to_owned(), |next| format!("{next}\n{more}"))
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
        Box::pin(self.routed(call, Caller::Main))
    }
}

struct OwnerRoute {
    route: Arc<BrowserRoute>,
}

impl Toolbox for OwnerRoute {
    fn specs(&self) -> Vec<ToolSpec> {
        self.route
            .owner
            .specs()
            .into_iter()
            .filter(|spec| MAIN_TOOLS.contains(&spec.name.as_str()))
            .collect()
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
        Box::pin(self.route.routed(call, Caller::Main))
    }
}

#[cfg(test)]
#[path = "browser_route.test.rs"]
mod tests;
