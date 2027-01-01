use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use dotori_core::tool::Told;
use dotori_secret::Secret;
use http_body_util::BodyExt;
use http_body_util::Full;
use http_body_util::Limited;
use http_body_util::StreamBody;
use http_body_util::combinators::BoxBody;
use hyper::HeaderMap;
use hyper::Method;
use hyper::Request;
use hyper::Response;
use hyper::StatusCode;
use hyper::body::Bytes;
use hyper::body::Frame;
use hyper::body::Incoming;
use hyper::header::AUTHORIZATION;
use hyper::header::CONNECTION;
use hyper::header::CONTENT_TYPE;
use hyper::header::HeaderValue;
use hyper::header::ORIGIN;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use hyper_util::rt::TokioTimer;
use serde_json::Value;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tokio::sync::RwLockReadGuard;
use tokio::sync::Semaphore;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;

use crate::Given;
use crate::Tab;
use crate::Tool;
use crate::call_marked;
use crate::picture;

/// The path the server answers on for the main session. A run with a browser tab of its own,
/// such as a sub-session, is given the path with its name after a slash.
pub const PATH: &str = "/mcp";
/// The stateless protocol version, which carries its version in every request.
pub const MODERN: &str = "2026-07-28";
/// The protocol versions the server speaks, newest first.
pub const VERSIONS: [&str; 3] = [MODERN, "2025-11-25", "2025-06-18"];
const LEGACY: [&str; 2] = ["2025-11-25", "2025-06-18"];
const PROTOCOL: &str = "mcp-protocol-version";
const METHOD_HEADER: &str = "mcp-method";
const NAME_HEADER: &str = "mcp-name";
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";
/// The key in the `_meta` of a picture in an answer under which this server names the file that
/// keeps it.
pub const KEPT: &str = "dotori/kept";
const SUBSCRIPTION_KEY: &str = "io.modelcontextprotocol/subscriptionId";
const KEEP_ALIVE: Duration = Duration::from_secs(25);
const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 64;
const HEADER_WAIT: Duration = Duration::from_secs(10);
const BODY_WAIT: Duration = Duration::from_secs(30);
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const HEADER_MISMATCH: i64 = -32020;
const UNSUPPORTED_VERSION: i64 = -32022;

type Body = BoxBody<Bytes, Infallible>;

/// The tools a server offers. Replacing them with a list that reads differently tells every
/// client listening for `toolsListChanged`.
#[derive(Clone)]
pub struct Tools {
    list: Arc<RwLock<Vec<Arc<dyn Tool>>>>,
    changed: Arc<watch::Sender<u64>>,
}

impl std::fmt::Debug for Tools {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tools").finish_non_exhaustive()
    }
}

impl Tools {
    fn new(tools: Vec<Arc<dyn Tool>>) -> Self {
        Self {
            list: Arc::new(RwLock::new(tools)),
            changed: Arc::new(watch::Sender::new(0)),
        }
    }

    pub async fn read(&self) -> RwLockReadGuard<'_, Vec<Arc<dyn Tool>>> {
        self.list.read().await
    }

    pub async fn replace(&self, tools: Vec<Arc<dyn Tool>>) {
        let mut list = self.list.write().await;
        let run = Tab::Run(String::new());
        let differs = listing(&list, &run) != listing(&tools, &run);
        *list = tools;
        drop(list);
        if differs {
            self.changed
                .send_modify(|count| *count = count.wrapping_add(1));
        }
    }
}

/// The tools and the token a client must send as a bearer token.
pub struct Server {
    token: Secret<String>,
    tools: Tools,
}

enum Reply {
    Nothing,
    Json(StatusCode, Value),
    Listen { id: Value, tools: bool },
}

#[derive(Clone, Copy, PartialEq)]
enum Era {
    Legacy,
    Modern,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server").finish_non_exhaustive()
    }
}

impl Server {
    pub fn new(token: Secret<String>, tools: Vec<Arc<dyn Tool>>) -> Self {
        Self {
            token,
            tools: Tools::new(tools),
        }
    }

    /// The tools this server offers, which a reload replaces while it serves.
    pub fn tools(&self) -> Tools {
        self.tools.clone()
    }

    /// Serves every connection on `listener` until the future is dropped.
    pub async fn serve(self, listener: TcpListener) {
        let server = Arc::new(self);
        let open = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        loop {
            let Ok(permit) = Arc::clone(&open).acquire_owned().await else {
                return;
            };
            let stream = match listener.accept().await {
                Ok((stream, _)) => stream,
                Err(_) => {
                    time::sleep(ACCEPT_PAUSE).await;
                    continue;
                }
            };
            let server = Arc::clone(&server);
            tokio::spawn(async move {
                let _permit = permit;
                let service = service_fn(move |request| {
                    let server = Arc::clone(&server);
                    async move { Ok::<_, Infallible>(server.handle(request).await) }
                });
                let _ = http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(HEADER_WAIT)
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    }

    async fn handle(&self, request: Request<Incoming>) -> Response<Body> {
        let tab = match request.uri().path().strip_prefix(PATH) {
            Some("") => Tab::Main,
            Some(rest) => match rest.strip_prefix('/').and_then(Tab::run) {
                Some(tab) => tab,
                None => return plain(StatusCode::NOT_FOUND),
            },
            None => return plain(StatusCode::NOT_FOUND),
        };
        let proved = request
            .headers()
            .get(AUTHORIZATION)
            .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "))
            .is_some_and(|token| self.token.matches(token));
        if !proved {
            let mut refused = plain(StatusCode::UNAUTHORIZED);
            refused
                .headers_mut()
                .insert(CONNECTION, HeaderValue::from_static("close"));
            return refused;
        }
        if let Some(origin) = request.headers().get(ORIGIN)
            && !local_origin(origin.to_str().unwrap_or_default())
        {
            return plain(StatusCode::FORBIDDEN);
        }
        if request.method() != Method::POST {
            return plain(StatusCode::METHOD_NOT_ALLOWED);
        }
        let headers = request.headers().clone();
        let read = time::timeout(
            BODY_WAIT,
            Limited::new(request.into_body(), MAX_BODY).collect(),
        );
        let body = match read.await {
            Ok(Ok(body)) => body.to_bytes(),
            Ok(Err(_)) => return plain(StatusCode::PAYLOAD_TOO_LARGE),
            Err(_) => return plain(StatusCode::REQUEST_TIMEOUT),
        };
        match self.reply(&body, Some(&headers), tab).await {
            Reply::Nothing => plain(StatusCode::ACCEPTED),
            Reply::Json(status, reply) if status == StatusCode::BAD_REQUEST && reply.is_null() => {
                plain(status)
            }
            Reply::Json(status, reply) => Response::builder()
                .status(status)
                .header(CONTENT_TYPE, "application/json")
                .body(Full::new(Bytes::from(reply.to_string())).boxed())
                .unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR)),
            Reply::Listen { id, tools } => self.listen(id, tools),
        }
    }

    /// The reply to one JSON-RPC message, or `None` for a notification or a response.
    pub async fn answer(&self, body: &[u8]) -> Option<Value> {
        match self.reply(body, None, Tab::Main).await {
            Reply::Json(_, reply) => Some(reply),
            Reply::Nothing | Reply::Listen { .. } => None,
        }
    }

    async fn reply(&self, body: &[u8], headers: Option<&HeaderMap>, tab: Tab) -> Reply {
        let header = |name: &str| {
            headers.map(|headers| {
                headers
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned)
            })
        };
        let Ok(message) = serde_json::from_slice::<Value>(body) else {
            return Reply::Json(
                StatusCode::OK,
                failure(Value::Null, PARSE_ERROR, "not JSON"),
            );
        };
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return match message.get("id") {
                Some(_) => Reply::Nothing,
                None => Reply::Json(
                    StatusCode::OK,
                    failure(Value::Null, INVALID_REQUEST, "not a request"),
                ),
            };
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let meta = params.get("_meta");
        let asked = meta.and_then(|meta| meta.get(VERSION_KEY));
        let said = header(PROTOCOL).flatten();
        let era = if asked.is_some()
            || said.as_deref() == Some(MODERN)
            || matches!(method, "server/discover" | "subscriptions/listen")
        {
            Era::Modern
        } else {
            Era::Legacy
        };
        if era == Era::Legacy
            && let Some(said) = &said
            && !VERSIONS.contains(&said.as_str())
        {
            return Reply::Json(StatusCode::BAD_REQUEST, Value::Null);
        }
        let Some(id) = message.get("id").cloned() else {
            return Reply::Nothing;
        };
        let refuse = |status: StatusCode, code: i64, detail: &str, data: Option<Value>| {
            let mut refused = failure(id.clone(), code, detail);
            if let Some(data) = data {
                refused["error"]["data"] = data;
            }
            Reply::Json(status, refused)
        };
        if era == Era::Modern {
            let Some(asked) = asked.and_then(Value::as_str) else {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    INVALID_PARAMS,
                    "the request carries no protocol version in its _meta",
                    None,
                );
            };
            if asked != MODERN {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    UNSUPPORTED_VERSION,
                    "unsupported protocol version",
                    Some(json!({ "supported": VERSIONS, "requested": asked })),
                );
            }
            if meta.and_then(|meta| meta.get(CAPABILITIES_KEY)).is_none() {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    INVALID_PARAMS,
                    "the request carries no client capabilities in its _meta",
                    None,
                );
            }
            if headers.is_some() {
                let named = match method {
                    "tools/call" | "prompts/get" => params.get("name").and_then(Value::as_str),
                    "resources/read" => params.get("uri").and_then(Value::as_str),
                    _ => None,
                };
                let mismatch = if said.as_deref() != Some(asked) {
                    Some(PROTOCOL)
                } else if header(METHOD_HEADER).flatten().as_deref() != Some(method) {
                    Some(METHOD_HEADER)
                } else if let Some(named) = named
                    && header(NAME_HEADER)
                        .flatten()
                        .and_then(|value| header_text(&value))
                        .as_deref()
                        != Some(named)
                {
                    Some(NAME_HEADER)
                } else {
                    None
                };
                if let Some(mismatch) = mismatch {
                    return refuse(
                        StatusCode::BAD_REQUEST,
                        HEADER_MISMATCH,
                        &format!("the {mismatch} header does not match the request"),
                        None,
                    );
                }
            }
        }
        let result = match (era, method) {
            (Era::Legacy, "initialize") => Ok(initialize(&params)),
            (Era::Modern, "server/discover") => Ok(json!({
                "supportedVersions": VERSIONS,
                "capabilities": { "tools": { "listChanged": true } },
                "ttlMs": 0,
                "cacheScope": "private",
            })),
            (Era::Modern, "subscriptions/listen") => {
                let tools = params
                    .get("notifications")
                    .and_then(|asked| asked.get("toolsListChanged"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                return Reply::Listen { id, tools };
            }
            (_, "ping") => Ok(json!({})),
            (era, "tools/list") => {
                let tools = listing(&self.tools.read().await, &tab);
                Ok(match era {
                    Era::Modern => json!({ "tools": tools, "ttlMs": 0, "cacheScope": "private" }),
                    Era::Legacy => json!({ "tools": tools }),
                })
            }
            (_, "tools/call") => self.call(&params, tab).await,
            _ => Err((NO_METHOD, format!("no method `{method}`"))),
        };
        match (era, result) {
            (Era::Legacy, Ok(result)) => Reply::Json(
                StatusCode::OK,
                json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            ),
            (Era::Modern, Ok(mut result)) => {
                result["resultType"] = json!("complete");
                result["_meta"] = json!({ SERVER_INFO_KEY: server_info() });
                Reply::Json(
                    StatusCode::OK,
                    json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                )
            }
            (Era::Modern, Err((NO_METHOD, detail))) => {
                refuse(StatusCode::NOT_FOUND, NO_METHOD, &detail, None)
            }
            (_, Err((code, detail))) => Reply::Json(StatusCode::OK, failure(id, code, &detail)),
        }
    }

    fn listen(&self, id: Value, tools: bool) -> Response<Body> {
        let (sender, receiver) = mpsc::channel::<Bytes>(8);
        let mut changes = self.tools.changed.subscribe();
        tokio::spawn(async move {
            let granted = if tools {
                json!({ "toolsListChanged": true })
            } else {
                json!({})
            };
            let acknowledged = json!({
                "jsonrpc": "2.0",
                "method": "notifications/subscriptions/acknowledged",
                "params": { "_meta": { SUBSCRIPTION_KEY: id }, "notifications": granted },
            });
            if sender.send(event(&acknowledged)).await.is_err() {
                return;
            }
            let ended = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "resultType": "complete", "_meta": { SUBSCRIPTION_KEY: id } },
            });
            if !tools {
                let _ = sender.send(event(&ended)).await;
                return;
            }
            let changed = json!({
                "jsonrpc": "2.0",
                "method": "notifications/tools/list_changed",
                "params": { "_meta": { SUBSCRIPTION_KEY: id } },
            });
            loop {
                let next = tokio::select! {
                    seen = changes.changed() => match seen {
                        Ok(()) => event(&changed),
                        Err(_) => {
                            let _ = sender.send(event(&ended)).await;
                            return;
                        }
                    },
                    () = time::sleep(KEEP_ALIVE) => Bytes::from_static(b":\n\n"),
                    () = sender.closed() => return,
                };
                if sender.send(next).await.is_err() {
                    return;
                }
            }
        });
        let frames = futures_util::stream::unfold(receiver, |mut receiver| async move {
            receiver
                .recv()
                .await
                .map(|bytes| (Ok::<_, Infallible>(Frame::data(bytes)), receiver))
        });
        Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, "text/event-stream")
            .header("cache-control", "no-cache")
            .header("x-accel-buffering", "no")
            .body(BodyExt::boxed(StreamBody::new(frames)))
            .unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR))
    }

    async fn call(&self, params: &Value, tab: Tab) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((INVALID_PARAMS, String::from("a tool call needs a name")))?;
        let tool = self
            .tools
            .read()
            .await
            .iter()
            .find(|tool| tool.name() == name && is_seen(tool.as_ref(), &tab))
            .cloned();
        let tool = tool.ok_or_else(|| (INVALID_PARAMS, format!("no tool named `{name}`")))?;
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let (given, failed) = match call_marked(tool.as_ref(), tab, arguments).await {
            Ok(given) => (given, false),
            Err(text) => (Given::from(text), true),
        };
        let mut content = vec![json!({ "type": "text", "text": given.text })];
        for path in given.pictures {
            content.push(shown(path).await);
        }
        Ok(json!({ "content": content, "isError": failed }))
    }
}

async fn shown(path: PathBuf) -> Value {
    let asked = path.clone();
    let read = tokio::task::spawn_blocking(move || picture::read(&asked)).await;
    match read.ok().flatten() {
        Some(picture) => json!({
            "type": "image",
            "data": picture.data,
            "mimeType": picture.media_type,
            "_meta": { KEPT: path.to_string_lossy() },
        }),
        None => json!({
            "type": "text",
            "text": Told::happened("").next(picture::unseen(&path)).text(),
        }),
    }
}

fn is_seen(tool: &dyn Tool, tab: &Tab) -> bool {
    *tab != Tab::Main || !tool.only_in_runs()
}

fn listing(tools: &[Arc<dyn Tool>], tab: &Tab) -> Vec<Value> {
    tools
        .iter()
        .filter(|tool| is_seen(tool.as_ref(), tab))
        .map(|tool| {
            json!({
                "name": tool.name().as_str(),
                "description": tool.description(),
                "inputSchema": tool.input_schema(),
            })
        })
        .collect()
}

fn server_info() -> Value {
    json!({ "name": "dotori", "version": env!("CARGO_PKG_VERSION") })
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked
        .filter(|asked| LEGACY.contains(asked))
        .unwrap_or(LEGACY[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": server_info(),
    })
}

fn event(message: &Value) -> Bytes {
    Bytes::from(format!("data: {message}\n\n"))
}

fn header_text(value: &str) -> Option<String> {
    match value
        .strip_prefix("=?base64?")
        .and_then(|rest| rest.strip_suffix("?="))
    {
        Some(encoded) => base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok()),
        None => Some(value.to_owned()),
    }
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn plain(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(Full::new(Bytes::new()).boxed());
    *response.status_mut() = status;
    response
}

fn local_origin(origin: &str) -> bool {
    let authority = origin
        .split_once("://")
        .map_or(origin, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or_default();
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|host| {
        authority == *host
            || authority
                .strip_prefix(host)
                .is_some_and(|port| port.starts_with(':'))
    })
}

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
