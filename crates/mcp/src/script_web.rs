//! Shared `fetch` and `vault` host bridge for QuickJS scripts: routine checks and script
//! connectors. Keeps secret placeholders bound to their hosts and screens responses before
//! scripts can read them.

use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_core::lock::locked;
use dotori_secret::Secret;
use reqwest::Url;
use serde_json::Map;
use serde_json::Value as Json;
use serde_json::json;

use crate::fetch::WebRequest;
use crate::held::Held;
use crate::held::Secrets;
use crate::held::Source;
use crate::intranet::inside;
use crate::intranet::literal;
use crate::routine::Web;
use crate::script::value::Value;
use crate::script::value::from_json;
use crate::script::value::number;
use crate::script::value::object;
use crate::script::value::string;
use crate::script::value::to_json;

pub(crate) const WEB: &str = "web";
pub(crate) const VAULT: &str = "vault";
const LONGEST_LOG: usize = 2_000;
const FETCHES: usize = 20;
const SESSION_LIKE: usize = 16;
const MAX_URL_BYTES: usize = 16 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;

pub(crate) const WEB_PRELUDE: &str = r#"const vault = (name, id) => {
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
};"#;

fn bare(host: &str) -> String {
    host.trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase()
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

pub(crate) struct ScriptWeb<'a> {
    web: &'a dyn Web,
    secrets: &'a dyn Secrets,
    allowed_hosts: Option<Vec<String>>,
    always_stay: bool,
    fetches: AtomicUsize,
    held: Held,
    answers: Mutex<Vec<Answer>>,
    jar: Mutex<Vec<Cookie>>,
}

impl<'a> ScriptWeb<'a> {
    pub(crate) fn new(
        web: &'a dyn Web,
        secrets: &'a dyn Secrets,
        allowed_hosts: Option<Vec<String>>,
        always_stay: bool,
    ) -> Result<Self, String> {
        let allowed_hosts = allowed_hosts.map(|hosts| {
            hosts
                .into_iter()
                .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
                .collect()
        });
        Ok(Self {
            web,
            secrets,
            allowed_hosts,
            always_stay,
            fetches: AtomicUsize::new(0),
            held: Held::new()?,
            answers: Mutex::new(Vec::new()),
            jar: Mutex::new(Vec::new()),
        })
    }

    pub(crate) fn held(&self) -> &Held {
        &self.held
    }

    pub(crate) async fn fetch(&self, args: &[Value]) -> Result<Value, String> {
        if self.fetches.fetch_add(1, Ordering::SeqCst) >= FETCHES {
            return Err(format!("a script fetches at most {FETCHES} times a run"));
        }
        let written = args.first().map(string).unwrap_or_default();
        let url = Url::parse(&written).map_err(|error| format!("not a URL: {error}"))?;
        let host = url.host_str().map(bare).ok_or("the URL has no host")?;
        if let Some(allowed) = &self.allowed_hosts
            && !allowed.iter().any(|listed| listed == &host)
        {
            return Err(format!(
                "this connector may reach only {}, not {host}",
                allowed.join(", ")
            ));
        }
        let options = args.get(1).map(to_json).unwrap_or(Json::Null);
        let mut carried_secret = false;
        let mut fill = |text: &str, max_len: usize| -> Result<String, String> {
            let filled = self.held.fill(text, &host, max_len)?;
            carried_secret |= filled.secret;
            Ok(filled.text)
        };
        let filled_url = fill(&written, MAX_URL_BYTES)?;
        let mut headers: Vec<(String, Secret<String>)> = Vec::new();
        if let Some(given) = options.get("headers").and_then(Json::as_object) {
            for (name, value) in given {
                let value = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned);
                headers.push((name.clone(), Secret::new(fill(&value, MAX_HEADER_BYTES)?)));
            }
        }
        let body = match options.get("body").and_then(Json::as_str) {
            Some(body) => Some(fill(body, crate::fetch::MAX_SENT)?),
            None => None,
        };
        let sent = Url::parse(&filled_url).map_err(|error| format!("not a URL: {error}"))?;
        if sent.host_str().map(bare).as_deref() != Some(host.as_str()) {
            return Err(String::from("a secret cannot be part of a URL's host"));
        }
        if carried_secret && sent.scheme() != "https" && !literal(&sent).is_some_and(inside) {
            return Err(String::from(
                "something from the vault goes only over https, or to an IP address inside the \
                 owner's network",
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
        let given_for_host = self.held.opened_for(&host);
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
                stay: self.always_stay || carried_secret || carried,
                inside: given_for_host,
            })
            .await
            .map_err(|error| self.held.masked(&error))?;
        let mut shown = Map::new();
        for (name, value) in answer.headers {
            if name.eq_ignore_ascii_case("set-cookie") {
                if sent.scheme() == "https" && answer.elsewhere.is_none() {
                    self.keep_cookie(&host, value.expose())?;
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

    pub(crate) fn body(&self, args: &[Value]) -> Result<Value, String> {
        let mut answers = self.answers();
        let answer = answer(&mut answers, args)?;
        answer.read = true;
        Ok(from_json(&json!(
            self.held.screen(&answer.body, &answer.host)?
        )))
    }

    pub(crate) fn take(&self, args: &[Value]) -> Result<Value, String> {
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
        let placeholder = self.held.hold(&path, &found, &[host], Source::Answer)?;
        Ok(from_json(&json!(placeholder)))
    }

    pub(crate) fn open(&self, args: &[Value]) -> Result<Value, String> {
        let name = args.first().map(string).unwrap_or_default();
        let id = args
            .get(1)
            .filter(|id| !matches!(id, Value::Null | Value::Undefined))
            .map(string);
        let opened = self.secrets.open(&name, id.as_deref())?;
        let hosts: Vec<String> = match &self.allowed_hosts {
            Some(allowed) => {
                let common: Vec<String> = opened
                    .hosts
                    .iter()
                    .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
                    .filter(|h| allowed.iter().any(|listed| listed == h))
                    .collect();
                if common.is_empty() {
                    return Err(format!(
                        "`{name}` is bound to {}, which shares no host with this connector's hosts ({})",
                        opened.hosts.join(", "),
                        allowed.join(", ")
                    ));
                }
                common
            }
            None => opened.hosts,
        };
        let placeholder = self
            .held
            .hold(&name, opened.value.expose(), &hosts, Source::Vault)?;
        Ok(object(vec![
            (
                String::from("id"),
                opened.id.map_or(Value::Null, |id| from_json(&json!(id))),
            ),
            (String::from("secret"), from_json(&json!(placeholder))),
        ]))
    }

    pub(crate) fn base64(&self, args: &[Value]) -> Result<Value, String> {
        let text = args.first().map(string).unwrap_or_default();
        Ok(from_json(&json!(self.held.base64(&text)?)))
    }

    fn cookies_for(&self, host: &str) -> String {
        self.jar()
            .iter()
            .filter(|cookie| cookie.host == host)
            .map(|cookie| format!("{}={}", cookie.name, cookie.value.expose()))
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn keep_cookie(&self, host: &str, set: &str) -> Result<(), String> {
        let mut parts = set.split(';');
        let Some((name, value)) = parts.next().and_then(|pair| pair.split_once('=')) else {
            return Ok(());
        };
        let (name, value) = (name.trim().to_owned(), value.trim().to_owned());
        if name.is_empty() {
            return Ok(());
        }
        let gone = parts.any(|attribute| {
            let (key, given) = attribute.split_once('=').unwrap_or((attribute, ""));
            key.trim().eq_ignore_ascii_case("max-age")
                && given.trim().parse::<i64>().is_ok_and(|age| age <= 0)
        });
        if value.len() >= SESSION_LIKE {
            self.held
                .hold(&name, &value, &[host.to_owned()], Source::Answer)?;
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
        Ok(())
    }

    fn answers(&self) -> MutexGuard<'_, Vec<Answer>> {
        locked(&self.answers)
    }

    fn jar(&self) -> MutexGuard<'_, Vec<Cookie>> {
        locked(&self.jar)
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

pub(crate) fn with_logs(logs: &[String], error: &str) -> String {
    if logs.is_empty() {
        return error.to_owned();
    }
    format!("{}\n\n{error}", logs.join("\n"))
}

pub(crate) fn short(line: &str) -> String {
    if line.chars().count() <= LONGEST_LOG {
        return line.to_owned();
    }
    let kept: String = line.chars().take(LONGEST_LOG).collect();
    format!("{kept}...")
}
