//! Runs a script connector's `async function call(tool, input, { fetch, tls, vault, state, now })`.
//! The script reaches only the hosts its metadata lists over `fetch` (without redirects) or
//! implicit `tls.connect`, receives vault secrets only as host-bound placeholders, and has no
//! access to other dotori tools.

use std::time::Duration;

use serde_json::Map;
use serde_json::Value as Json;
use serde_json::json;
use tokio::time;

use crate::held::Secrets;
use crate::routine::Web;
use crate::script::check_syntax as raw_check_syntax;
use crate::script::engine;
use crate::script::value::BoxFuture;
use crate::script::value::Host;
use crate::script::value::Native;
use crate::script::value::Value;
use crate::script::value::from_json;
use crate::script::value::to_json;
use crate::script_web::ScriptWeb;
use crate::script_web::VAULT;
use crate::script_web::WEB;
use crate::script_web::WEB_PRELUDE;
use crate::tls::TLS;
use crate::tls::TLS_PRELUDE;
use crate::tls::TlsDialer;
use crate::tls::TlsPool;

const RUN_WAIT: Duration = Duration::from_secs(30);
const LONGEST_RETURN: usize = 30_000;
/// Maximum serialized character length of a connector's persisted JSON state.
pub const LONGEST_STATE: usize = 16_000;
const LONGEST_LOG: usize = 2_000;
const CTX: &str = "ctx";

/// What one invocation of a script connector needs to run.
#[derive(Debug)]
pub struct CallRequest<'a> {
    pub source: &'a str,
    pub hosts: &'a [String],
    pub tool: &'a str,
    pub input: &'a Json,
    pub state: &'a Map<String, Json>,
    pub now_ms: i64,
}

/// What one invocation of a script connector returned.
#[derive(Clone, Debug, PartialEq)]
pub struct CallResult {
    pub value: Json,
    pub state: Map<String, Json>,
    pub state_changed: bool,
    pub logs: Vec<String>,
}

/// Parses `source` in QuickJS without executing top-level statements.
pub fn check_syntax(source: &str) -> Result<(), String> {
    raw_check_syntax(source)
}

/// Runs `request.source`'s `call(tool, input, ctx)` once.
pub async fn call(
    request: CallRequest<'_>,
    web: &dyn Web,
    tls: &dyn TlsDialer,
    secrets: &dyn Secrets,
) -> Result<CallResult, String> {
    raw_check_syntax(request.source)?;
    let hosts = request.hosts.to_vec();
    let host = ConnectorHost {
        web: ScriptWeb::new(web, secrets, Some(hosts.clone()), true)?,
        tls: TlsPool::new(tls, hosts),
        tool: request.tool.to_owned(),
        input: request.input.clone(),
        state: Json::Object(request.state.clone()),
        now_ms: request.now_ms,
    };
    let code = format!(
        "{WEB_PRELUDE}\n{TLS_PRELUDE}\n{RUNNER_HEAD}\n{source}\n{RUNNER_TAIL}",
        source = request.source,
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
            "__dotori_tls",
            Native {
                kind: TLS,
                data: Json::Null,
            },
        ),
        (
            "__dotori_ctx",
            Native {
                kind: CTX,
                data: Json::Null,
            },
        ),
    ];
    let ran = time::timeout(RUN_WAIT, engine::evaluate(&code, &host, natives))
        .await
        .map_err(|_| {
            format!(
                "the connector ran for more than {} seconds and was stopped",
                RUN_WAIT.as_secs()
            )
        })?
        .map_err(|error| host.web.held().masked(&error))?;
    let (raw_logs, ended) = ran;
    let held = host.web.held();
    if let Some(reason) = held.tainted() {
        return Err(reason);
    }
    for line in &raw_logs {
        if held.holds_placeholder_str(line) {
            return Err(String::from(
                "connector logs cannot hold a vault placeholder",
            ));
        }
        if let Some(secret_name) = held.contains_any_vault(line) {
            return Err(format!(
                "connector logs carried `{secret_name}` from the vault and were stopped"
            ));
        }
    }
    let logs: Vec<String> = raw_logs
        .iter()
        .map(|line| short(&held.masked(line)))
        .collect();
    let value = ended.map_err(|error| with_logs(&logs, &held.masked(&error)))?;
    let envelope = to_json(&value);
    let returned = envelope.get("value").cloned().unwrap_or(Json::Null);
    if held.holds_placeholder(&returned) {
        return Err(with_logs(
            &logs,
            "a connector cannot return a vault placeholder",
        ));
    }
    let returned_text = returned.to_string();
    if let Some(secret_name) = held.contains_any_vault(&returned_text) {
        return Err(with_logs(
            &logs,
            &format!("the connector result carried `{secret_name}` from the vault and was stopped"),
        ));
    }
    if returned_text.chars().count() > LONGEST_RETURN {
        return Err(with_logs(
            &logs,
            &format!("connector returned more than {LONGEST_RETURN} characters; return less"),
        ));
    }
    let next_state = match envelope.get("state") {
        Some(Json::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    let next_state_json = Json::Object(next_state.clone());
    if held.holds_placeholder(&next_state_json) {
        return Err(with_logs(
            &logs,
            "connector state cannot hold a vault placeholder",
        ));
    }
    let next_state_text = next_state_json.to_string();
    if let Some(secret_name) = held.contains_any_vault(&next_state_text) {
        return Err(with_logs(
            &logs,
            &format!("connector state carried `{secret_name}` from the vault and was stopped"),
        ));
    }
    if next_state_text.chars().count() > LONGEST_STATE {
        return Err(with_logs(
            &logs,
            &format!("state holds more than {LONGEST_STATE} characters; keep less in it"),
        ));
    }
    let state_changed = next_state != *request.state;
    Ok(CallResult {
        value: returned,
        state: next_state,
        state_changed,
        logs,
    })
}

const RUNNER_HEAD: &str = r#"const __dotori_state = __dotori_ctx.state();
const __dotori_tool = __dotori_ctx.tool();
const __dotori_input = __dotori_ctx.input();
const __dotori_now = new Date(__dotori_ctx.now());
const __dotori_state_api = Object.freeze({
  get: (key) => __dotori_state[key],
  set: (key, value) => {
    if (value === undefined) delete __dotori_state[key];
    else __dotori_state[key] = JSON.parse(JSON.stringify(value));
  },
  delete: (key) => { delete __dotori_state[key]; },
});
const __dotori_call = (() => {"#;

const RUNNER_TAIL: &str = r#"
if (typeof call !== 'function') throw new Error('the file has no `async function call`');
return call;
})();
if (typeof __dotori_call !== 'function') throw new Error('the file has no `async function call`');
const __dotori_result = await __dotori_call(__dotori_tool, __dotori_input, Object.freeze({
  fetch,
  tls,
  vault,
  state: __dotori_state_api,
  now: __dotori_now,
}));
return {
  value: __dotori_result === undefined ? null : JSON.parse(JSON.stringify(__dotori_result)),
  state: __dotori_state,
};"#;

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

struct ConnectorHost<'a> {
    web: ScriptWeb<'a>,
    tls: TlsPool<'a>,
    tool: String,
    input: Json,
    state: Json,
    now_ms: i64,
}

impl Host for ConnectorHost<'_> {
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
                (WEB, "fetch") => self.web.fetch(&args).await,
                (WEB, "body") => self.web.body(&args),
                (WEB, "take") => self.web.take(&args),
                (VAULT, "open") => self.web.open(&args),
                (VAULT, "base64") => self.web.base64(&args),
                (TLS, "connect") => self.tls.connect(&args, self.web.held()).await,
                (TLS, "write") => self.tls.write(&args, self.web.held()).await,
                (TLS, "read_line") => self.tls.read_line(&args, self.web.held()).await,
                (TLS, "read_exact") => self.tls.read_exact(&args, self.web.held()).await,
                (TLS, "close") => self.tls.close(&args),
                (CTX, "tool") => Ok(from_json(&json!(self.tool))),
                (CTX, "input") => Ok(from_json(&self.input)),
                (CTX, "state") => Ok(from_json(&self.state)),
                (CTX, "now") => Ok(Value::Number(self.now_ms as f64)),
                _ => Err(format!("`{method}` is not something a connector can call")),
            }
        })
    }

    fn property(&self, _this: &Native, _name: &str) -> Option<Value> {
        None
    }

    fn at_once(&self, this: &Native, method: &str) -> bool {
        !matches!(
            (this.kind, method),
            (WEB, "fetch") | (TLS, "connect" | "write" | "read_line" | "read_exact")
        )
    }
}

#[cfg(test)]
#[path = "connector.test.rs"]
mod tests;
