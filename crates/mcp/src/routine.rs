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
use std::sync::MutexGuard;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_secret::Secret;
use reqwest::Url;
use serde_json::Map;
use serde_json::Value as Json;
use serde_json::json;
use tokio::time;

use crate::fetch::WebAnswer;
use crate::fetch::WebFetch;
use crate::fetch::WebRequest;
use crate::held::Held;
pub use crate::held::NoSecrets;
pub use crate::held::Opened;
pub use crate::held::Secrets;
use crate::held::Source;
use crate::script::engine;
use crate::script::value::BoxFuture;
use crate::script::value::Host;
use crate::script::value::Native;
use crate::script::value::Value;
use crate::script::value::from_json;
use crate::script::value::number;
use crate::script::value::object;
use crate::script::value::string;
use crate::script::value::to_json;

const FETCHES: usize = 20;
const RUN_WAIT: Duration = Duration::from_secs(60);
const RUN_WAIT_WITH_TOOLS: Duration = Duration::from_secs(5 * 60);
const TOOL_CALLS: usize = 30;
const LONGEST_FIRED: usize = 8_000;
const LONGEST_STATE: usize = 16_000;
const LONGEST_LOG: usize = 2_000;
const WEB: &str = "web";
const SESSION_LIKE: usize = 16;
const VAULT: &str = "vault";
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
        web,
        secrets,
        tools,
        tool_names: tool_names.clone(),
        fetches: AtomicUsize::new(0),
        tool_calls: AtomicUsize::new(0),
        stopped_before: Mutex::new(None),
        held: Held::new()?,
        answers: Mutex::new(Vec::new()),
        jar: Mutex::new(Vec::new()),
    };
    let code = format!(
        "const __dotori_state = {state};\nconst __dotori_tool_names = {names};\n{PRELUDE}\n{source}\n;{CALL}",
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

const PRELUDE: &str = r#"const vault = (name, id) => {
  const opened = __dotori_vault.open(String(name), id === undefined || id === null ? null : String(id));
  return Object.freeze({ id: opened.id, secret: () => opened.secret });
};
vault.base64 = (text) => __dotori_vault.base64(String(text));
const fetch = async (url, options = {}) => {
  const headers = { ...(options.headers ?? {}) };
  let body = options.body ?? null;
  if (body !== null && typeof body === 'object') {
    body = JSON.stringify(body);
    if (!Object.keys(headers).some((name) => name.toLowerCase() === 'content-type')) {
      headers['content-type'] = 'application/json';
    }
  }
  const got = await __dotori_web.fetch(String(url), {
    method: options.method ?? 'GET',
    headers,
    body: body === null ? null : String(body),
  });
  return {
    status: got.status,
    ok: got.status >= 200 && got.status < 300,
    headers: got.headers,
    text: async () => __dotori_web.body(got.id),
    json: async () => JSON.parse(__dotori_web.body(got.id)),
    secret: (path) => __dotori_web.take(got.id, String(path)),
  };
};
const tools = Object.freeze(Object.fromEntries(__dotori_tool_names.map((name) => [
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

struct Answer {
    host: String,
    body: String,
    read: bool,
}

struct Cookie {
    host: String,
    name: String,
    value: Secret<String>,
}

struct Routine<'a> {
    web: &'a dyn Web,
    secrets: &'a dyn Secrets,
    tools: &'a dyn CheckTools,
    tool_names: Vec<String>,
    fetches: AtomicUsize,
    tool_calls: AtomicUsize,
    stopped_before: Mutex<Option<String>>,
    held: Held,
    answers: Mutex<Vec<Answer>>,
    jar: Mutex<Vec<Cookie>>,
}

impl Routine<'_> {
    async fn fetch(&self, args: &[Value]) -> Result<Value, String> {
        if let Some(tool) = self.stopped_before() {
            return Err(format!(
                "the try stopped before `{tool}`; nothing is fetched after it"
            ));
        }
        if self.fetches.fetch_add(1, Ordering::SeqCst) >= FETCHES {
            return Err(format!("a check fetches at most {FETCHES} times a run"));
        }
        let written = args.first().map(string).unwrap_or_default();
        let url = Url::parse(&written).map_err(|error| format!("not a URL: {error}"))?;
        let host = url
            .host_str()
            .ok_or("the URL has no host")?
            .to_ascii_lowercase();
        let options = args.get(1).map(to_json).unwrap_or(Json::Null);
        let mut secret = false;
        let mut fill = |text: &str| -> Result<String, String> {
            let filled = self.held.fill(text, &host)?;
            secret |= filled.secret;
            Ok(filled.text)
        };
        let filled_url = fill(&written)?;
        let mut headers: Vec<(String, Secret<String>)> = Vec::new();
        if let Some(given) = options.get("headers").and_then(Json::as_object) {
            for (name, value) in given {
                let value = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned);
                headers.push((name.clone(), Secret::new(fill(&value)?)));
            }
        }
        let body = match options.get("body").and_then(Json::as_str) {
            Some(body) => Some(fill(body)?),
            None => None,
        };
        let sent = Url::parse(&filled_url).map_err(|error| format!("not a URL: {error}"))?;
        if sent.host_str().map(str::to_ascii_lowercase).as_deref() != Some(host.as_str()) {
            return Err(String::from("a secret cannot be part of a URL's host"));
        }
        if secret && sent.scheme() != "https" {
            return Err(String::from(
                "something from the vault goes only over https",
            ));
        }
        let cookies = if sent.scheme() == "https" {
            self.cookies_for(&host)
        } else {
            String::new()
        };
        let carried = !cookies.is_empty()
            && !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("cookie"));
        if carried {
            headers.push((String::from("cookie"), Secret::new(cookies)));
        }
        let answer = self
            .web
            .send(WebRequest {
                url: filled_url,
                method: options
                    .get("method")
                    .and_then(Json::as_str)
                    .unwrap_or("GET")
                    .to_owned(),
                headers,
                body,
                stay: secret || carried,
            })
            .await
            .map_err(|error| self.held.masked(&error))?;
        let mut shown = Map::new();
        for (name, value) in answer.headers {
            if name.eq_ignore_ascii_case("set-cookie") {
                if sent.scheme() == "https" && answer.elsewhere.is_none() {
                    self.keep_cookie(&host, value.expose());
                }
                continue;
            }
            shown.insert(name, json!(self.held.screen(value.expose(), &host)?));
        }
        let id = {
            let mut answers = self.answers();
            answers.push(Answer {
                host,
                body: answer.body,
                read: false,
            });
            answers.len() - 1
        };
        Ok(object(vec![
            (
                String::from("status"),
                Value::Number(f64::from(answer.status)),
            ),
            (String::from("headers"), from_json(&Json::Object(shown))),
            (String::from("id"), Value::Number(id as f64)),
        ]))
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
        if self.held.holds_placeholder(&input) {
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

    fn body(&self, args: &[Value]) -> Result<Value, String> {
        let mut answers = self.answers();
        let answer = answer(&mut answers, args)?;
        answer.read = true;
        Ok(from_json(&json!(
            self.held.screen(&answer.body, &answer.host)?
        )))
    }

    fn take(&self, args: &[Value]) -> Result<Value, String> {
        let path = args.get(1).map(string).unwrap_or_default();
        let (host, found) = {
            let mut answers = self.answers();
            let answer = answer(&mut answers, args)?;
            if answer.read {
                return Err(String::from(
                    "call res.secret before res.text() or res.json(), so the script never reads the value",
                ));
            }
            let body: Json = serde_json::from_str(&answer.body)
                .map_err(|_| format!("the answer is not JSON, so it has no `{path}`"))?;
            let found = path
                .split('.')
                .try_fold(&body, |at, key| match at {
                    Json::Array(items) => key.parse::<usize>().ok().and_then(|n| items.get(n)),
                    _ => at.get(key),
                })
                .and_then(|found| match found {
                    Json::String(text) => Some(text.clone()),
                    Json::Number(number) => Some(number.to_string()),
                    _ => None,
                })
                .ok_or_else(|| format!("the answer has no text or number at `{path}`"))?;
            (answer.host.clone(), found)
        };
        Ok(from_json(&json!(self.held.hold(
            &path,
            &found,
            &[host],
            Source::Answer
        ))))
    }

    fn open(&self, args: &[Value]) -> Result<Value, String> {
        let name = args.first().map(string).unwrap_or_default();
        let id = args
            .get(1)
            .filter(|id| !matches!(id, Value::Null | Value::Undefined))
            .map(string);
        let opened = self.secrets.open(&name, id.as_deref())?;
        let secret = self
            .held
            .hold(&name, opened.value.expose(), &opened.hosts, Source::Vault);
        Ok(object(vec![
            (
                String::from("id"),
                opened.id.map_or(Value::Null, |id| from_json(&json!(id))),
            ),
            (String::from("secret"), from_json(&json!(secret))),
        ]))
    }

    fn cookies_for(&self, host: &str) -> String {
        self.jar()
            .iter()
            .filter(|cookie| cookie.host == host)
            .map(|cookie| format!("{}={}", cookie.name, cookie.value.expose()))
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn keep_cookie(&self, host: &str, set: &str) {
        let mut parts = set.split(';');
        let Some((name, value)) = parts.next().and_then(|pair| pair.split_once('=')) else {
            return;
        };
        let (name, value) = (name.trim().to_owned(), value.trim().to_owned());
        if name.is_empty() {
            return;
        }
        let gone = parts.any(|attribute| {
            let (key, given) = attribute.split_once('=').unwrap_or((attribute, ""));
            key.trim().eq_ignore_ascii_case("max-age")
                && given.trim().parse::<i64>().is_ok_and(|age| age <= 0)
        });
        if value.len() >= SESSION_LIKE {
            self.held
                .hold(&name, &value, &[host.to_owned()], Source::Answer);
        }
        let mut jar = self.jar();
        jar.retain(|cookie| !(cookie.name == name && cookie.host == host));
        if !gone {
            jar.push(Cookie {
                host: host.to_owned(),
                name,
                value: Secret::new(value),
            });
        }
    }

    fn answers(&self) -> MutexGuard<'_, Vec<Answer>> {
        self.answers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn jar(&self) -> MutexGuard<'_, Vec<Cookie>> {
        self.jar
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn answer<'a>(answers: &'a mut [Answer], args: &[Value]) -> Result<&'a mut Answer, String> {
    let id = args.first().map(number).unwrap_or(-1.0);
    if id < 0.0 || id.fract() != 0.0 {
        return Err(String::from("not an answer of this run"));
    }
    answers
        .get_mut(id as usize)
        .ok_or_else(|| String::from("not an answer of this run"))
}

impl Host for Routine<'_> {
    fn call<'a>(
        &'a self,
        this: &'a Native,
        method: &'a str,
        args: Vec<Value>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            match (this.kind, method) {
                (WEB, "fetch") => self.fetch(&args).await,
                (WEB, "body") => self.body(&args),
                (WEB, "take") => self.take(&args),
                (TOOLS, "call") => self.tool(&args).await,
                (VAULT, "open") => self.open(&args),
                (VAULT, "base64") => {
                    let text = args.first().map(string).unwrap_or_default();
                    Ok(from_json(&json!(self.held.base64(&text)?)))
                }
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
