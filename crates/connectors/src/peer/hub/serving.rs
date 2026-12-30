//! The page a browser opens on the port the other PCs use, and the WebSocket the page opens its
//! line through. The page's files hold nothing of the owner's and go to anyone who can reach the
//! port. What the owner says goes only through the line, which asks for the key of a window the
//! owner approved, the same as from the phone app.

use std::net::IpAddr;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_link::wire::Ends;
use futures_util::SinkExt;
use futures_util::StreamExt;
use http_body_util::Full;
use hyper::HeaderMap;
use hyper::Method;
use hyper::Request;
use hyper::Response;
use hyper::StatusCode;
use hyper::body::Bytes;
use hyper::body::Incoming;
use hyper::header;
use hyper::header::HeaderName;
use hyper::header::HeaderValue;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use hyper_util::rt::TokioTimer;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::io::DuplexStream;
use tokio::net::TcpStream;
use tokio::time;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::Hub;
use super::dialing::Caller;

pub(super) const BROWSING: usize = 64;
pub(super) const BROWSING_FROM_ONE: usize = 16;
const LINE: &str = "/line";
const NAMED_BY_CONTENT: &str = "/_expo/static/";
const FIRST_FILE: &str = "index.html";
const HEADERS_WAIT: Duration = Duration::from_secs(10);
const LONGEST_VISIT: Duration = Duration::from_secs(300);
const CARRIED_AT_ONCE: usize = 64 * 1024;
const LARGEST_MESSAGE: usize = 1024 * 1024;
const RULES: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; \
    object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

const KINDS: [(&str, &str); 12] = [
    ("html", "text/html; charset=utf-8"),
    ("js", "text/javascript; charset=utf-8"),
    ("css", "text/css; charset=utf-8"),
    ("json", "application/json"),
    ("webmanifest", "application/manifest+json"),
    ("wasm", "application/wasm"),
    ("png", "image/png"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
    ("woff2", "font/woff2"),
];

impl Hub {
    pub(super) async fn serve_page(self: Arc<Self>, stream: TcpStream, from: IpAddr) {
        let Some(turn) = self.browsing.enter(from) else {
            return;
        };
        let _ = stream.set_nodelay(true);
        let mut door = self.door.subscribe();
        let service = service_fn(|request| {
            let hub = Arc::clone(&self);
            async move { Ok::<_, std::convert::Infallible>(hub.answer_browser(request, from).await) }
        });
        let visit = http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(HEADERS_WAIT)
            .serve_connection(TokioIo::new(stream), service)
            .with_upgrades();
        tokio::select! {
            _ = time::timeout(LONGEST_VISIT, visit) => {}
            _ = door.wait_for(|door| door.page.is_none()) => {}
        }
        drop(turn);
    }

    async fn answer_browser(
        self: Arc<Self>,
        request: Request<Incoming>,
        from: IpAddr,
    ) -> Response<Full<Bytes>> {
        let Some(folder) = self.door.borrow().page.clone() else {
            return only(StatusCode::NOT_FOUND);
        };
        if request.uri().path() == LINE {
            return self.open_page_line(request, from);
        }
        if request.method() != Method::GET && request.method() != Method::HEAD {
            return only(StatusCode::METHOD_NOT_ALLOWED);
        }
        file(&folder, request.uri().path(), request.headers()).await
    }

    fn open_page_line(
        self: Arc<Self>,
        mut request: Request<Incoming>,
        from: IpAddr,
    ) -> Response<Full<Bytes>> {
        let Some(accept) = asked_socket(&request) else {
            return only(StatusCode::BAD_REQUEST);
        };
        if !from_own_page(request.headers()) {
            return only(StatusCode::FORBIDDEN);
        }
        let Some(turn) = self.greeting.enter(from) else {
            return only(StatusCode::SERVICE_UNAVAILABLE);
        };
        let upgrading = hyper::upgrade::on(&mut request);
        let mut door = self.door.subscribe();
        tokio::spawn(async move {
            let Ok(Ok(upgraded)) = time::timeout(HEADERS_WAIT, upgrading).await else {
                return;
            };
            let limits = WebSocketConfig::default()
                .max_message_size(Some(LARGEST_MESSAGE))
                .max_frame_size(Some(LARGEST_MESSAGE));
            let socket = WebSocketStream::from_raw_socket(
                TokioIo::new(upgraded),
                Role::Server,
                Some(limits),
            )
            .await;
            let (near, far) = tokio::io::duplex(CARRIED_AT_ONCE);
            tokio::spawn(self.greet(Ends::over(far), Caller::Page, turn));
            tokio::select! {
                () = carry(socket, near) => {}
                _ = door.wait_for(|door| door.page.is_none()) => {}
            }
        });
        let mut response = only(StatusCode::SWITCHING_PROTOCOLS);
        let headers = response.headers_mut();
        headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        headers.insert(header::SEC_WEBSOCKET_ACCEPT, accept);
        response
    }
}

async fn carry(socket: WebSocketStream<impl AsyncRead + AsyncWrite + Unpin>, near: DuplexStream) {
    let (mut to_page, mut from_page) = socket.split();
    let (mut from_line, mut to_line) = tokio::io::split(near);
    let hears = async {
        while let Some(Ok(message)) = from_page.next().await {
            match message {
                Message::Binary(bytes) => {
                    if to_line.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
                Message::Ping(_) | Message::Pong(_) => {}
                Message::Text(_) | Message::Close(_) | Message::Frame(_) => break,
            }
        }
    };
    let says = async {
        let mut bytes = vec![0u8; CARRIED_AT_ONCE];
        while let Ok(read @ 1..) = from_line.read(&mut bytes).await {
            let message = Message::Binary(Bytes::copy_from_slice(&bytes[..read]));
            if to_page.send(message).await.is_err() {
                return;
            }
        }
        let _ = to_page.close().await;
    };
    tokio::select! {
        () = hears => {}
        () = says => {}
    }
}

fn asked_socket(request: &Request<Incoming>) -> Option<HeaderValue> {
    let headers = request.headers();
    let wanted = request.method() == Method::GET
        && names(headers, &header::CONNECTION, "upgrade")
        && names(headers, &header::UPGRADE, "websocket")
        && names(headers, &header::SEC_WEBSOCKET_VERSION, "13");
    let key = headers.get(header::SEC_WEBSOCKET_KEY)?;
    wanted
        .then(|| HeaderValue::from_str(&derive_accept_key(key.as_bytes())).ok())
        .flatten()
}

fn names(headers: &HeaderMap, header: &HeaderName, word: &str) -> bool {
    headers
        .get_all(header)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|part| part.trim().eq_ignore_ascii_case(word))
}

fn from_own_page(headers: &HeaderMap) -> bool {
    let said = |header| headers.get(header).and_then(|value| value.to_str().ok());
    let (Some(origin), Some(host)) = (said(header::ORIGIN), said(header::HOST)) else {
        return false;
    };
    origin
        .split_once("://")
        .is_some_and(|(_, page)| page.eq_ignore_ascii_case(host))
}

fn takes_gzip(headers: &HeaderMap) -> bool {
    names(headers, &header::ACCEPT_ENCODING, "gzip")
}

fn within(folder: &Path, asked: &str) -> Option<PathBuf> {
    let asked = asked.strip_prefix('/')?;
    let plain = !asked.contains(['\\', ':', '%', '\0'])
        && Path::new(asked)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    let is_screen = !asked.rsplit('/').next()?.contains('.');
    if asked.is_empty() || (plain && is_screen) {
        return Some(folder.join(FIRST_FILE));
    }
    plain.then(|| folder.join(asked))
}

async fn file(folder: &Path, asked: &str, headers: &HeaderMap) -> Response<Full<Bytes>> {
    let Some((path, kind)) = within(folder, asked).and_then(|path| {
        let extension = path.extension()?.to_str()?;
        let (_, kind) = KINDS.iter().find(|(known, _)| *known == extension)?;
        Some((path, *kind))
    }) else {
        return only(StatusCode::NOT_FOUND);
    };
    let tag = tokio::fs::metadata(&path).await.ok().and_then(version_of);
    if tag.is_some() && headers.get(header::IF_NONE_MATCH) == tag.as_ref() {
        return only(StatusCode::NOT_MODIFIED);
    }
    let packed = match takes_gzip(headers) {
        true => {
            let mut packed = path.clone().into_os_string();
            packed.push(".gz");
            tokio::fs::read(packed).await.ok()
        }
        false => None,
    };
    let is_packed = packed.is_some();
    let bytes = match packed {
        Some(bytes) => bytes,
        None => match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(_) => return only(StatusCode::NOT_FOUND),
        },
    };
    let mut response = only(StatusCode::OK);
    *response.body_mut() = Full::new(Bytes::from(bytes));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Some(tag) = tag {
        headers.insert(header::ETAG, tag);
    }
    if asked.starts_with(NAMED_BY_CONTENT) {
        let forever = HeaderValue::from_static("public, max-age=31536000, immutable");
        headers.insert(header::CACHE_CONTROL, forever);
    }
    if is_packed {
        headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    response
}

fn version_of(file: std::fs::Metadata) -> Option<HeaderValue> {
    let changed = file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    HeaderValue::from_str(&format!("W/\"{:x}-{:x}\"", changed.as_nanos(), file.len())).ok()
}

fn only(status: StatusCode) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::default());
    *response.status_mut() = status;
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CACHE_CONTROL, "no-cache"),
        (header::CONTENT_SECURITY_POLICY, RULES),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

#[cfg(test)]
#[path = "serving.test.rs"]
mod tests;
