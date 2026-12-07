//! Runs a routine's check script: a file's `async function check({ fetch, state, now })`, which
//! looks at something, such as a price, without the model. It fires the routine by returning a
//! value, which the model then gets with the routine's task, and fires nothing by returning
//! nothing.
//!
//! The script reaches the network through `fetch` to public addresses only. `state` is what the
//! routine kept from its last run, and what the script leaves in it is kept for the next.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_secret::Secret;
use serde_json::Map;
use serde_json::Value as Json;
use serde_json::json;
use tokio::time;

use crate::fetch::WebAnswer;
use crate::fetch::WebFetch;
use crate::fetch::WebRequest;
use crate::script::engine;
use crate::script::value::BoxFuture;
use crate::script::value::Host;
use crate::script::value::Native;
use crate::script::value::Value;
use crate::script::value::from_json;
use crate::script::value::object;
use crate::script::value::string;
use crate::script::value::to_json;

const FETCHES: usize = 20;
const RUN_WAIT: Duration = Duration::from_secs(60);
const LONGEST_FIRED: usize = 8_000;
const LONGEST_STATE: usize = 16_000;
const LONGEST_LOG: usize = 2_000;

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

/// What one run of a check script came to.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    /// What the script returned, which fires the routine, or `None` when it returned nothing.
    pub fired: Option<Json>,
    /// What the script left in `state`.
    pub state: Map<String, Json>,
    /// What it logged, for a trial run.
    pub logs: Vec<String>,
}

/// Runs the check script in `source` once, with `state` from its last run.
pub async fn check(
    source: &str,
    state: &Map<String, Json>,
    web: &dyn Web,
    now_ms: i64,
) -> Result<Checked, String> {
    let host = Routine {
        web,
        fetches: AtomicUsize::new(0),
    };
    let code = format!(
        "const __dotori_state = {state};\n{source}\n;{CALL}",
        state = Json::Object(state.clone()),
        CALL = call(now_ms),
    );
    let web_native = Native {
        kind: "web",
        data: Json::Null,
    };
    let ran = time::timeout(
        RUN_WAIT,
        engine::evaluate(&code, &host, vec![("__dotori_web", web_native)]),
    )
    .await
    .map_err(|_| {
        format!(
            "the check ran for more than {} seconds and was stopped",
            RUN_WAIT.as_secs()
        )
    })??;
    let (logs, ended) = ran;
    let logs: Vec<String> = logs.iter().map(|line| short(line)).collect();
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
    Ok(Checked { fired, state, logs })
}

fn call(now_ms: i64) -> String {
    format!(
        r#"if (typeof check !== 'function') throw new Error('the file has no `async function check`');
const fetch = async (url, options = {{}}) => {{
  const got = await __dotori_web.fetch(String(url), {{
    method: options.method ?? 'GET',
    headers: options.headers ?? {{}},
    body: options.body === undefined || options.body === null ? null : String(options.body),
  }});
  return {{
    status: got.status,
    ok: got.status >= 200 && got.status < 300,
    headers: got.headers,
    text: async () => got.body,
    json: async () => JSON.parse(got.body),
  }};
}};
const state = {{
  get: (key) => __dotori_state[key],
  set: (key, value) => {{
    if (value === undefined) delete __dotori_state[key];
    else __dotori_state[key] = JSON.parse(JSON.stringify(value));
  }},
  delete: (key) => {{ delete __dotori_state[key]; }},
}};
const fired = await check({{ fetch, state, now: new Date({now_ms}) }});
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
    web: &'a dyn Web,
    fetches: AtomicUsize,
}

impl Host for Routine<'_> {
    fn call<'a>(
        &'a self,
        this: &'a Native,
        method: &'a str,
        args: Vec<Value>,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if (this.kind, method) != ("web", "fetch") {
                return Err(format!("`{method}` is not something a check can call"));
            }
            if self.fetches.fetch_add(1, Ordering::SeqCst) >= FETCHES {
                return Err(format!("a check fetches at most {FETCHES} times a run"));
            }
            let url = args.first().map(string).unwrap_or_default();
            let options = args.get(1).map(to_json).unwrap_or(Json::Null);
            let headers = options
                .get("headers")
                .and_then(Json::as_object)
                .map(|headers| {
                    headers
                        .iter()
                        .map(|(name, value)| {
                            let value = value
                                .as_str()
                                .map_or_else(|| value.to_string(), str::to_owned);
                            (name.clone(), Secret::new(value))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let answer = self
                .web
                .send(WebRequest {
                    url,
                    method: options
                        .get("method")
                        .and_then(Json::as_str)
                        .unwrap_or("GET")
                        .to_owned(),
                    headers,
                    body: options
                        .get("body")
                        .and_then(Json::as_str)
                        .map(str::to_owned),
                })
                .await?;
            let headers: Map<String, Json> = answer
                .headers
                .into_iter()
                .map(|(name, value)| (name, json!(value.into_inner())))
                .collect();
            Ok(object(vec![
                (
                    String::from("status"),
                    Value::Number(f64::from(answer.status)),
                ),
                (String::from("headers"), from_json(&Json::Object(headers))),
                (String::from("body"), from_json(&json!(answer.body))),
            ]))
        })
    }

    fn property(&self, _this: &Native, _name: &str) -> Option<Value> {
        None
    }

    fn at_once(&self, _this: &Native, _method: &str) -> bool {
        false
    }
}

#[cfg(test)]
#[path = "routine.test.rs"]
mod tests;
