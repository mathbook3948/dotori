//! The main session's tools as a routine's check calls them: `await tools.read_desktop({ ... })`,
//! with the same name and the same input as the model gives. Nobody sits at the window while a
//! check runs, so a check gets only what needs no one: the tools of the daemon's `asking` and the
//! desktop tools, minus the browser tools that reach the owner, the tools that always wait for
//! the owner's OK, and the tools that run commands or change files. `fill_login` is the one browser tool of the owner's a check has: in the
//! check's own tab it fills only when no pick is needed, and never asks. A call that would wait
//! for the owner fails instead, and the model, which can ask, does it after the check returns.
//! What a check sends by address goes only to the hosts its routine lists, and a check that reads
//! this PC runs no code in the browser, since that code reaches any host. For the same reason a
//! check takes no picture of a page.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use dotori_connectors::tool::basic::READ_FILE;
use dotori_connectors::tool::document::READ_DOCUMENT;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::Toolbox;
use dotori_mcp::Tab;
use dotori_mcp::browser::FILL_LOGIN;
use dotori_mcp::browser::MAIN_TOOLS;
use dotori_mcp::browser::READ;
use dotori_mcp::browser::RUN;
use dotori_mcp::browser::SCREENSHOT;
use dotori_mcp::browser::TOOLS as BROWSER_TOOLS;
use dotori_mcp::routine::CheckAnswer;
use dotori_mcp::routine::CheckFailure;
use dotori_mcp::routine::CheckTools;
use dotori_mcp::routine::NoCheckTools;
use dotori_mcp::routine::ToolFuture;
use serde_json::Value;
use uuid::Uuid;

use crate::browser_route::BrowserRoute;
use crate::confirm::ALWAYS;
use crate::confirm::Asking;
use crate::confirm::COMMANDS;
use crate::desktop;
use crate::desktop::Desktops;
use crate::desktop::READ_DESKTOP;
use crate::desktop::SCREENSHOT_DESKTOP;
use crate::routines;

const FETCH_URL: &str = "fetch_url";
const PRIVATE: [&str; 4] = [READ_FILE, READ_DOCUMENT, READ_DESKTOP, SCREENSHOT_DESKTOP];

/// What a run of a check is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The routine's own run, where each call does what it says.
    Run,
    /// The trial before the routine is saved: a call that changes something does not run, and the
    /// trial ends there as passing.
    Try,
    /// One read a routine repeats while it waits for something: it runs only when it changes
    /// nothing, and what it gives goes to no other tool, so its hosts are not listed.
    Watch,
}

/// Where a check finds the tools its routine lists.
pub(crate) trait CheckToolbox: Send + Sync {
    /// The names a routine may list in `tools`, sorted.
    fn listable(&self) -> Vec<String>;

    /// The `tools` of one run of a check that lists `listed`, which is not empty, and reaches
    /// only `hosts`.
    fn open(
        &self,
        listed: &[String],
        hosts: &[String],
        mode: Mode,
    ) -> Result<Box<dyn CheckTools>, String>;

    /// The `tools` of one run of a check that lists `listed` and reaches only `hosts`.
    fn tools_for(
        &self,
        listed: &[String],
        hosts: &[String],
        mode: Mode,
    ) -> Result<Box<dyn CheckTools>, String> {
        if listed.is_empty() {
            Ok(Box::new(NoCheckTools))
        } else {
            self.open(listed, hosts, mode)
        }
    }
}

/// A PC with no tool server, as in a test: a check that lists a tool fails.
#[cfg(test)]
pub(crate) struct NoCheckToolbox;

#[cfg(test)]
impl CheckToolbox for NoCheckToolbox {
    fn listable(&self) -> Vec<String> {
        Vec::new()
    }

    fn open(
        &self,
        _listed: &[String],
        _hosts: &[String],
        _mode: Mode,
    ) -> Result<Box<dyn CheckTools>, String> {
        Err(String::from("this PC has no tools for a check to call"))
    }
}

/// The tools of the daemon: the ones `asking` gates for the main session, and the desktop.
pub(crate) struct DaemonCheckToolbox {
    pub(crate) asking: Arc<Asking>,
    pub(crate) desktops: Arc<Desktops>,
    pub(crate) browser: Arc<BrowserRoute>,
    pub(crate) connectors: Option<Arc<crate::script_connectors::ScriptConnectors>>,
    pub(crate) settings: Option<std::path::PathBuf>,
}

impl DaemonCheckToolbox {
    fn listable_here(asking: &Asking) -> Vec<String> {
        let mut names: Vec<String> = asking
            .specs()
            .into_iter()
            .chain(desktop::tool_specs())
            .map(|spec| spec.name.as_str().to_owned())
            .chain([FILL_LOGIN.to_owned()])
            .filter(|name| {
                (!MAIN_TOOLS.contains(&name.as_str()) || name == FILL_LOGIN)
                    && !ALWAYS.contains(&name.as_str())
                    && !COMMANDS.contains(&name.as_str())
                    && name != SCREENSHOT
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

impl CheckToolbox for DaemonCheckToolbox {
    fn listable(&self) -> Vec<String> {
        Self::listable_here(&self.asking)
    }

    fn open(
        &self,
        listed: &[String],
        hosts: &[String],
        mode: Mode,
    ) -> Result<Box<dyn CheckTools>, String> {
        Ok(Box::new(OneRun {
            asking: Arc::clone(&self.asking),
            desktops: Arc::clone(&self.desktops),
            browser: Arc::clone(&self.browser),
            connectors: self.connectors.clone(),
            settings: self.settings.clone(),
            listed: listed.to_vec(),
            hosts: hosts.to_vec(),
            mode,
            tab: Tab::Run(Uuid::now_v7().simple().to_string()),
            calls: AtomicU64::new(0),
        }))
    }
}

struct OneRun {
    asking: Arc<Asking>,
    desktops: Arc<Desktops>,
    browser: Arc<BrowserRoute>,
    connectors: Option<Arc<crate::script_connectors::ScriptConnectors>>,
    settings: Option<std::path::PathBuf>,
    listed: Vec<String>,
    hosts: Vec<String>,
    mode: Mode,
    tab: Tab,
    calls: AtomicU64,
}

impl OneRun {
    async fn reaches(&self, call: &ToolCall) -> Result<(), String> {
        match call.name.as_str() {
            FETCH_URL | READ => match serde_json::from_str::<Value>(&call.input)
                .ok()
                .as_ref()
                .and_then(|input| input.get("url"))
            {
                Some(url) => routines::reaches(&self.hosts, url.as_str().unwrap_or_default()),
                None => Ok(()),
            },
            RUN if self
                .listed
                .iter()
                .any(|listed| PRIVATE.contains(&listed.as_str())) =>
            {
                Err(format!(
                    "`{RUN}` runs code that reaches any host, so a check that also lists a tool \
                     that reads this PC cannot use it"
                ))
            }
            other => {
                if let Some(connectors) = self.connectors.clone()
                    && let Some((server, _)) = other.split_once("__")
                {
                    let server = server.to_owned();
                    let tool = other.to_owned();
                    let routine_hosts = self.hosts.clone();
                    let settings_path = self.settings.clone();
                    tokio::task::spawn_blocking(move || {
                        if let Some(path) = settings_path {
                            let settings = crate::settings::Settings::load(&path)?;
                            if crate::connector_add::taken_by_mcp(&settings.mcp, &server) {
                                return Ok(());
                            }
                        }
                        if let Some(meta) = connectors.meta_only(&server)? {
                            let missing: Vec<&str> = meta
                                .hosts
                                .iter()
                                .map(String::as_str)
                                .filter(|host| {
                                    !routine_hosts
                                        .iter()
                                        .any(|allowed| allowed.eq_ignore_ascii_case(host))
                                })
                                .collect();
                            if !missing.is_empty() {
                                return Err(format!(
                                    "`{tool}` reaches {}, which must be listed in the routine's `hosts`",
                                    missing.join(", ")
                                ));
                            }
                        }
                        Ok::<(), String>(())
                    })
                    .await
                    .map_err(|error| error.to_string())??;
                }
                Ok(())
            }
        }
    }

    fn waits(&self, call: &ToolCall) -> bool {
        !desktop::is_desktop_tool(&call.name)
            && call.name != FILL_LOGIN
            && self.asking.needs_leave(call)
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        if desktop::is_desktop_tool(&call.name) {
            desktop::only_reads(&call.name)
        } else if call.name == FILL_LOGIN {
            false
        } else {
            self.asking.only_reads(call)
        }
    }

    fn repeats(&self, call: &ToolCall) -> bool {
        match call.name.as_str() {
            FETCH_URL | READ => serde_json::from_str::<Value>(&call.input)
                .is_ok_and(|input| input.get("url").is_some_and(Value::is_string)),
            _ => self.only_reads(call),
        }
    }

    async fn dispatch(&self, call: ToolCall) -> Result<ToolOutput, CheckFailure> {
        let failed = CheckFailure::Failed;
        if call.name == desktop::ACT_ON_DESKTOP {
            return self
                .desktops
                .act_under_leave(&call.input)
                .await
                .map_err(failed);
        }
        if desktop::is_desktop_tool(&call.name) {
            return self
                .desktops
                .run(&call.name, &call.input)
                .await
                .map_err(failed);
        }
        if BROWSER_TOOLS.contains(&call.name.as_str()) {
            return self
                .browser
                .in_tab(self.tab.clone(), call)
                .await
                .map_err(|error| failed(error.detail));
        }
        match self.asking.run_unasked(call) {
            Ok(running) => running.await.map_err(|error| failed(error.detail)),
            Err(call) => Err(waits_for_owner(&call.name)),
        }
    }

    async fn call(&self, name: &str, arguments: Value) -> Result<CheckAnswer, CheckFailure> {
        let call = ToolCall {
            id: ToolCallId::new(format!(
                "check-{}",
                self.calls.fetch_add(1, Ordering::SeqCst)
            )),
            name: name.to_owned(),
            input: arguments.to_string(),
        };
        if !DaemonCheckToolbox::listable_here(&self.asking)
            .iter()
            .any(|listable| listable == name)
        {
            return Err(CheckFailure::Failed(format!(
                "`{name}` is not a tool this PC has for a check right now"
            )));
        }
        if self.mode == Mode::Watch {
            if !self.repeats(&call) {
                return Err(CheckFailure::Failed(format!(
                    "a routine can only repeat a call that reads and needs nobody's OK, such as \
                     {FETCH_URL} or {READ} with a `url`, or a connector's read tool; `{name}` with \
                     this input is not one"
                )));
            }
        } else {
            self.reaches(&call).await.map_err(CheckFailure::Failed)?;
        }
        if self.mode == Mode::Try
            && let Some(unsaid) = self.asking.unplaced(&call)
        {
            return Err(CheckFailure::Failed(Told::from(unsaid).text()));
        }
        if self.waits(&call) {
            return Err(waits_for_owner(name));
        }
        if self.mode == Mode::Try && !self.only_reads(&call) {
            return Err(CheckFailure::TryStops);
        }
        let output = self.dispatch(call).await?;
        Ok(CheckAnswer {
            text: output.text,
            files: output
                .attachments
                .into_iter()
                .map(|attachment| attachment.path)
                .collect(),
        })
    }
}

fn waits_for_owner(name: &str) -> CheckFailure {
    CheckFailure::Failed(format!(
        "`{name}` waits for the owner's OK, and nobody is there while a check runs. Leave it out \
         of `tools` and have the routine's task do it after the check returns"
    ))
}

impl CheckTools for OneRun {
    fn names(&self) -> Vec<String> {
        self.listed.clone()
    }

    fn call(&self, name: &str, arguments: Value) -> ToolFuture<'_> {
        let name = name.to_owned();
        Box::pin(async move { self.call(&name, arguments).await })
    }
}

#[cfg(test)]
#[path = "check_tools.test.rs"]
mod tests;
