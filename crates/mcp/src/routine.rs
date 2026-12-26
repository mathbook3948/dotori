//! Runs a routine's check script: a file's
//! `async function check({ fetch, state, now, vault, tools })`, which looks at something, such as
//! a price, without the model. It fires the routine by returning a value, which the model then
//! gets with the routine's task, and fires nothing by returning nothing.
//!
//! The script reaches the network through `fetch` to public addresses only. `state` is what the
//! routine kept from its last run, and what the script leaves in it is kept for the next.
//! `vault(name)` opens what the owner gave dotori to keep, as placeholders the script never sees
//! through: see [`crate::held`]. Cookies a server sets over https stay with dotori for the run
//! and go back only to that host, over https, without the script seeing them.
//!
//! `tools` holds one async function for each tool the routine lists, named and called as the
//! model calls the tool, which gives `{ text, files, json() }`. A tool call never carries a
//! placeholder from the vault: they go only into `fetch`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::Map;
use serde_json::Value as Json;
use serde_json::json;
use tokio::time;

use crate::fetch::WebAnswer;
use crate::fetch::WebFetch;
use crate::fetch::WebRequest;
pub use crate::held::NoSecrets;
pub use crate::held::Opened;
pub use crate::held::Secrets;
use crate::script::engine;
use crate::script::value::BoxFuture;
use crate::script::value::Host;
use crate::script::value::Native;
use crate::script::value::Value;
use crate::script::value::from_json;
use crate::script::value::object;
use crate::script::value::string;
use crate::script::value::to_json;
use crate::script_web::ScriptWeb;
use crate::script_web::VAULT;
use crate::script_web::WEB;
use crate::script_web::WEB_PRELUDE;

const RUN_WAIT: Duration = Duration::from_secs(60);
const RUN_WAIT_WITH_TOOLS: Duration = Duration::from_secs(5 * 60);
const TOOL_CALLS: usize = 30;
const LONGEST_FIRED: usize = 8_000;
const LONGEST_STATE: usize = 16_000;
const LONGEST_LOG: usize = 2_000;
const TOOLS: &str = "tools";

/// A future [`Web`] returns.
pub type WebFuture<'a> = Pin<Box<dyn Future<Output = Result<WebAnswer, String>> + Send + 'a>>;

/// Where a script's `fetch` goes.
pub trait Web: Send + Sync {
    fn send(&self, request: WebRequest) -> WebFuture<'_>;
}

impl Web for WebFetch {
    fn send(&self, request: WebRequest) -> WebFuture<'_> {
        Box::pin(self.request(request))
    }
}

/// What a tool a check called gave back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckAnswer {
    pub text: String,
    /// The paths of the files it made, such as a picture.
    pub files: Vec<String>,
}

/// Why a tool a check called gave nothing back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckFailure {
    /// The call failed, for this reason, which the script gets as an `Error`.
    Failed(String),
    /// The call changes things and this run is a try: the run ends before it, as passing.
    TryStops,
}

/// A future [`CheckTools`] returns.
pub type ToolFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CheckAnswer, CheckFailure>> + Send + 'a>>;

/// The tools a check may call, which are the ones its `tools` lists.
pub trait CheckTools: Send + Sync {
    /// The names `tools` has in the script.
    fn names(&self) -> Vec<String>;

    /// Calls the tool `name` with its input `arguments`, as the model would.
    fn call(&self, name: &str, arguments: Json) -> ToolFuture<'_>;
}

/// A check that may call no tool.
#[derive(Debug)]
pub struct NoCheckTools;

impl CheckTools for NoCheckTools {
    fn names(&self) -> Vec<String> {
        Vec::new()
    }

    fn call(&self, name: &str, _arguments: Json) -> ToolFuture<'_> {
        let failed = format!("this check may not call `{name}`; list it in the routine's `tools`");
        Box::pin(async move { Err(CheckFailure::Failed(failed)) })
    }
}

/// What one run of a check script came to.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    /// What the script returned, which fires the routine, or `None` when it returned nothing.
    pub fired: Option<Json>,
    /// What the script left in `state`.
    pub state: Map<String, Json>,
    /// What it logged, for a trial run.
    pub logs: Vec<String>,
    /// The tool a trial run stopped before, because it changes things. Then nothing fired and
    /// `state` is what the run started with.
    pub stopped_before: Option<String>,
}

/// Runs the check script in `source` once, with `state` from its last run. `vault(name)` opens
/// from `secrets`, and `tools` has the functions of `tools`.
pub async fn check(
    source: &str,
    state: &Map<String, Json>,
    web: &dyn Web,
    secrets: &dyn Secrets,
    tools: &dyn CheckTools,
    now_ms: i64,
) -> Result<Checked, String> {
    let tool_names = tools.names();
    let run_wait = run_wait(&tool_names);
    let host = Routine {
        web: ScriptWeb::new(web, secrets, None, false)?,
        tools,
        tool_names: tool_names.clone(),
        tool_calls: AtomicUsize::new(0),
        stopped_before: Mutex::new(None),
    };
    let code = format!(
        "const __dotori_state = {state};\nconst __dotori_tool_names = {names};\n{WEB_PRELUDE}\n{TOOLS_PRELUDE}\n{source}\n;{CALL}",
        state = Json::Object(state.clone()),
        names = json!(tool_names),
        CALL = call(now_ms),
    );
    let natives = vec![
        (
            "__dotori_web",
            Native {
                kind: WEB,
                data: Json::Null,
            },
        ),
        (
            "__dotori_vault",
            Native {
                kind: VAULT,
                data: Json::Null,
            },
        ),
        (
            "__dotori_tools",
            Native {
                kind: TOOLS,
                data: Json::Null,
            },
        ),
    ];
    let ran = time::timeout(run_wait, engine::evaluate(&code, &host, natives))
        .await
        .map_err(|_| {
            format!(
                "the check ran for more than {} seconds and was stopped",
                run_wait.as_secs()
            )
        })??;
    let (logs, ended) = ran;
    if let Some(reason) = host.web.held().tainted() {
        return Err(reason);
    }
    let logs: Vec<String> = logs.iter().map(|line| short(line)).collect();
    if let Some(tool) = host.stopped_before() {
        return Ok(Checked {
            fired: None,
            state: state.clone(),
            logs,
            stopped_before: Some(tool),
        });
    }
    let value = ended.map_err(|error| with_logs(&logs, &error))?;
    let returned = to_json(&value);
    let fired = returned
        .get("fired")
        .cloned()
        .filter(|fired| !fired.is_null());
    if let Some(fired) = &fired
        && fired.to_string().chars().count() > LONGEST_FIRED
    {
        return Err(with_logs(
            &logs,
            &format!("check returned more than {LONGEST_FIRED} characters; return less"),
        ));
    }
    let state = match returned.get("state") {
        Some(Json::Object(state)) => state.clone(),
        _ => Map::new(),
    };
    if Json::Object(state.clone()).to_string().chars().count() > LONGEST_STATE {
        return Err(with_logs(
            &logs,
            &format!("state holds more than {LONGEST_STATE} characters; keep less in it"),
        ));
    }
    Ok(Checked {
        fired,
        state,
        logs,
        stopped_before: None,
    })
}

fn run_wait(tools: &[String]) -> Duration {
    if tools.is_empty() {
        RUN_WAIT
    } else {
        RUN_WAIT_WITH_TOOLS
    }
}

const TOOLS_PRELUDE: &str = r#"const tools = Object.freeze(Object.fromEntries(__dotori_tool_names.map((name) => [
  name,
  async (input) => {
    const got = await __dotori_tools.call(name, input === undefined || input === null ? {} : input);
    return Object.freeze({ text: got.text, files: got.files, json: () => JSON.parse(got.text) });
  },
])));"#;

fn call(now_ms: i64) -> String {
    format!(
        r#"if (typeof check !== 'function') throw new Error('the file has no `async function check`');
const state = {{
  get: (key) => __dotori_state[key],
  set: (key, value) => {{
    if (value === undefined) delete __dotori_state[key];
    else __dotori_state[key] = JSON.parse(JSON.stringify(value));
  }},
  delete: (key) => {{ delete __dotori_state[key]; }},
}};
const fired = await check({{ fetch, state, now: new Date({now_ms}), vault, tools }});
return {{ fired: fired === undefined ? null : JSON.parse(JSON.stringify(fired)), state: __dotori_state }};"#
    )
}

fn with_logs(logs: &[String], error: &str) -> String {
    if logs.is_empty() {
        return error.to_owned();
    }
    format!("{}\n\n{error}", logs.join("\n"))
}

fn short(line: &str) -> String {
    if line.chars().count() <= LONGEST_LOG {
        return line.to_owned();
    }
    let kept: String = line.chars().take(LONGEST_LOG).collect();
    format!("{kept}...")
}

struct Routine<'a> {
    web: ScriptWeb<'a>,
    tools: &'a dyn CheckTools,
    tool_names: Vec<String>,
    tool_calls: AtomicUsize,
    stopped_before: Mutex<Option<String>>,
}

impl Routine<'_> {
    async fn fetch(&self, args: &[Value]) -> Result<Value, String> {
        if let Some(tool) = self.stopped_before() {
            return Err(format!(
                "the try stopped before `{tool}`; nothing is fetched after it"
            ));
        }
        self.web.fetch(args).await
    }

    async fn tool(&self, args: &[Value]) -> Result<Value, String> {
        let name = args.first().map(string).unwrap_or_default();
        if let Some(tool) = self.stopped_before() {
            return Err(format!(
                "the try stopped before `{tool}`; no tool runs after it"
            ));
        }
        if !self.tool_names.contains(&name) {
            return Err(format!(
                "this check may not call `{name}`; list it in the routine's `tools`"
            ));
        }
        let input = args.get(1).map(to_json).unwrap_or(Json::Null);
        if !input.is_object() {
            return Err(format!("`{name}` takes an object of arguments"));
        }
        if self.web.held().holds_placeholder(&input) {
            return Err(String::from(
                "something from the vault goes only into fetch, never into a tool's arguments",
            ));
        }
        if self.tool_calls.fetch_add(1, Ordering::SeqCst) >= TOOL_CALLS {
            return Err(format!(
                "a check calls tools at most {TOOL_CALLS} times a run"
            ));
        }
        match self.tools.call(&name, input).await {
            Ok(answer) => Ok(object(vec![
                (String::from("text"), from_json(&json!(answer.text))),
                (String::from("files"), from_json(&json!(answer.files))),
            ])),
            Err(CheckFailure::Failed(error)) => Err(error),
            Err(CheckFailure::TryStops) => {
                *self
                    .stopped_before
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(name.clone());
                Err(format!("the try stops before `{name}`"))
            }
        }
    }

    fn stopped_before(&self) -> Option<String> {
        self.stopped_before
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl Host for Routine<'_> {
    fn call<'a>(
        &'a self,
        this: &'a Native,
        method: &'a str,
        args: Vec<Value>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if let Some(reason) = self.web.held().tainted() {
                return Err(reason);
            }
            match (this.kind, method) {
                (WEB, "fetch") => self.fetch(&args).await,
                (WEB, "body") => self.web.body(&args),
                (WEB, "take") => self.web.take(&args),
                (TOOLS, "call") => self.tool(&args).await,
                (VAULT, "open") => self.web.open(&args),
                (VAULT, "base64") => self.web.base64(&args),
                _ => Err(format!("`{method}` is not something a check can call")),
            }
        })
    }

    fn property(&self, _this: &Native, _name: &str) -> Option<Value> {
        None
    }

    fn at_once(&self, this: &Native, method: &str) -> bool {
        !matches!((this.kind, method), (WEB, "fetch") | (TOOLS, "call"))
    }
}

#[cfg(test)]
#[path = "routine.test.rs"]
mod tests;
