//! Implicit TLS connections for script connectors. Only hosts listed by the connector and
//! resolving solely to public addresses may be dialed, and inside the owner's network one the
//! script opened something from the vault for. Vault placeholders are filled on write
//! only for their bound hosts, and incoming reads are screened across a rolling overlap buffer
//! so chunked reads cannot slice a secret past detection.

use std::future::Future;
use std::net::IpAddr;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::lock::locked;
use serde_json::Value as Json;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::io::ReadHalf;
use tokio::io::WriteHalf;
use tokio::net::TcpStream;
use tokio::time;

use crate::fetch;
use crate::held::Held;
use crate::intranet;
use crate::script::value::Value;
use crate::script::value::from_json;
use crate::script::value::number;
use crate::script::value::string;
use crate::script::value::to_json;

pub(crate) const TLS: &str = "tls";
const MAX_CONNS: usize = 4;
const CONNECT_WAIT: Duration = Duration::from_secs(10);
const MAX_LINE_BYTES: usize = 64 * 1024;
const MAX_EXACT_BYTES: usize = 512 * 1024;
const MAX_TOTAL_READ: usize = 2 * 1024 * 1024;
const MAX_WRITE_BYTES: usize = 256 * 1024;
const MAX_TOTAL_WRITE: usize = 1024 * 1024;
const OVERLAP_FLOOR: usize = 4096;

pub(crate) const TLS_PRELUDE: &str = r#"const tls = Object.freeze({
  connect: async (options) => {
    const id = await __dotori_tls.connect(options);
    return Object.freeze({
      write: async (text) => { await __dotori_tls.write(id, String(text)); },
      readLine: async () => __dotori_tls.read_line(id),
      readExact: async (bytes) => __dotori_tls.read_exact(id, Number(bytes)),
      close: async () => { await __dotori_tls.close(id); },
    });
  },
});"#;

/// A bidirectional TLS stream returned by a [`TlsDialer`].
pub trait TlsStream: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> TlsStream for T {}

/// A future [`TlsDialer`] returns.
pub type TlsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Box<dyn TlsStream>, String>> + Send + 'a>>;

/// Opens an implicit TLS stream to `(host, port)`, also `inside` the owner's network when the
/// owner gave something from the vault for that host.
pub trait TlsDialer: Send + Sync {
    fn connect<'a>(&'a self, host: &'a str, port: u16, inside: bool) -> TlsFuture<'a>;
}

/// Dials public IP addresses, and inside ones where asked to, over implicit TLS using the system
/// trust store.
#[derive(Clone, Copy, Debug, Default)]
pub struct PublicTls;

impl TlsDialer for PublicTls {
    fn connect<'a>(&'a self, host: &'a str, port: u16, inside: bool) -> TlsFuture<'a> {
        Box::pin(async move { dial_tls(host, port, inside).await })
    }
}

/// Rejects every TLS connection, for runtimes or tests that do not allow TLS.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoTls;

impl TlsDialer for NoTls {
    fn connect<'a>(&'a self, host: &'a str, _port: u16, _inside: bool) -> TlsFuture<'a> {
        let error = format!("TLS connections are not enabled here (tried {host})");
        Box::pin(async move { Err(error) })
    }
}

pub(crate) fn validate_tls_host(host: &str) -> Result<String, String> {
    let trimmed = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err(String::from("tls.connect requires a host"));
    }
    let bare = trimmed.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<IpAddr>().is_ok() {
        return Err(format!("`{trimmed}` is an IP address; give a host name"));
    }
    if trimmed == "localhost" || trimmed.ends_with(".localhost") {
        return Err(format!("{trimmed} is this machine"));
    }
    Ok(trimmed)
}

async fn dial_tls(host: &str, port: u16, inside: bool) -> Result<Box<dyn TlsStream>, String> {
    let host = validate_tls_host(host)?;
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|error| format!("could not resolve {host}: {error}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("{host} has no address"));
    }
    if let Some(bad) = addrs
        .iter()
        .find(|addr| !(fetch::public(addr.ip()) || inside && intranet::inside(addr.ip())))
    {
        return Err(format!(
            "{host} resolves to non-public address {}",
            bad.ip()
        ));
    }
    let mut last_error = None;
    let mut connected = None;
    for addr in addrs {
        match time::timeout(CONNECT_WAIT, TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => {
                connected = Some(stream);
                break;
            }
            Ok(Err(error)) => last_error = Some(error.to_string()),
            Err(_) => last_error = Some(String::from("timed out")),
        }
    }
    let tcp = connected.ok_or_else(|| {
        format!(
            "could not connect to {host}:{port}: {}",
            last_error.unwrap_or_else(|| String::from("no reachable address"))
        )
    })?;
    let native =
        native_tls::TlsConnector::new().map_err(|error| format!("TLS failed to start: {error}"))?;
    let connector = tokio_native_tls::TlsConnector::from(native);
    let stream = time::timeout(CONNECT_WAIT, connector.connect(&host, tcp))
        .await
        .map_err(|_| format!("TLS handshake with {host}:{port} timed out"))?
        .map_err(|error| format!("TLS handshake with {host}:{port} failed: {error}"))?;
    Ok(Box::new(stream))
}

struct TlsReader {
    stream: BufReader<ReadHalf<Box<dyn TlsStream>>>,
    overlap: Vec<u8>,
}

struct TlsConn {
    host: String,
    reader: tokio::sync::Mutex<TlsReader>,
    writer: tokio::sync::Mutex<WriteHalf<Box<dyn TlsStream>>>,
    closed: AtomicBool,
}

pub(crate) struct TlsPool<'a> {
    dialer: &'a dyn TlsDialer,
    allowed_hosts: Vec<String>,
    conns: Mutex<Vec<Option<Arc<TlsConn>>>>,
    opened: AtomicUsize,
    total_read: AtomicUsize,
    total_written: AtomicUsize,
}

impl<'a> TlsPool<'a> {
    pub(crate) fn new(dialer: &'a dyn TlsDialer, allowed_hosts: Vec<String>) -> Self {
        let allowed_hosts = allowed_hosts
            .into_iter()
            .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
            .collect();
        Self {
            dialer,
            allowed_hosts,
            conns: Mutex::new(Vec::new()),
            opened: AtomicUsize::new(0),
            total_read: AtomicUsize::new(0),
            total_written: AtomicUsize::new(0),
        }
    }

    pub(crate) async fn connect(&self, args: &[Value], held: &Held) -> Result<Value, String> {
        if let Some(reason) = held.tainted() {
            return Err(reason);
        }
        let options = args.first().map(to_json).unwrap_or(Json::Null);
        let raw_host = options
            .get("host")
            .and_then(Json::as_str)
            .ok_or("tls.connect requires `{ host, port }`")?;
        let host = validate_tls_host(raw_host)?;
        if !self.allowed_hosts.iter().any(|allowed| allowed == &host) {
            return Err(format!(
                "this connector may reach only {}, not {host}",
                self.allowed_hosts.join(", ")
            ));
        }
        let port = options
            .get("port")
            .and_then(Json::as_u64)
            .filter(|port| (1..=65535).contains(port))
            .map(|port| port as u16)
            .ok_or("tls.connect requires an integer `port` between 1 and 65535")?;
        if self.opened.fetch_add(1, Ordering::SeqCst) >= MAX_CONNS {
            return Err(format!(
                "a connector opens at most {MAX_CONNS} TLS connections a run"
            ));
        }
        let stream = self
            .dialer
            .connect(&host, port, held.opened_for(&host))
            .await
            .map_err(|error| held.masked(&error))?;
        let (read_half, write_half) = tokio::io::split(stream);
        let conn = Arc::new(TlsConn {
            host,
            reader: tokio::sync::Mutex::new(TlsReader {
                stream: BufReader::new(read_half),
                overlap: Vec::new(),
            }),
            writer: tokio::sync::Mutex::new(write_half),
            closed: AtomicBool::new(false),
        });
        let mut conns = locked(&self.conns);
        let id = conns.len();
        conns.push(Some(conn));
        Ok(Value::Number(id as f64))
    }

    pub(crate) async fn write(&self, args: &[Value], held: &Held) -> Result<Value, String> {
        if let Some(reason) = held.tainted() {
            return Err(reason);
        }
        let conn = self.conn(args)?;
        if conn.closed.load(Ordering::SeqCst) {
            return Err(String::from("the TLS connection is closed"));
        }
        let text = args.get(1).map(string).unwrap_or_default();
        let filled = held
            .fill(&text, &conn.host, MAX_WRITE_BYTES)
            .map_err(|error| {
                if error.contains("expanded text is larger") {
                    format!("a single TLS write is at most {MAX_WRITE_BYTES} bytes")
                } else {
                    error
                }
            })?;
        let len = filled.text.len();
        let prev = self.total_written.fetch_add(len, Ordering::SeqCst);
        if prev.saturating_add(len) > MAX_TOTAL_WRITE {
            return Err(format!(
                "a connector writes at most {MAX_TOTAL_WRITE} TLS bytes a run"
            ));
        }
        let mut writer = conn.writer.lock().await;
        if conn.closed.load(Ordering::SeqCst) {
            return Err(String::from("the TLS connection is closed"));
        }
        writer
            .write_all(filled.text.as_bytes())
            .await
            .map_err(|error| held.masked(&format!("TLS write failed: {error}")))?;
        writer
            .flush()
            .await
            .map_err(|error| held.masked(&format!("TLS flush failed: {error}")))?;
        Ok(Value::Null)
    }

    pub(crate) async fn read_line(&self, args: &[Value], held: &Held) -> Result<Value, String> {
        if let Some(reason) = held.tainted() {
            return Err(reason);
        }
        let conn = self.conn(args)?;
        if conn.closed.load(Ordering::SeqCst) {
            return Err(String::from("the TLS connection is closed"));
        }
        let mut reader = conn.reader.lock().await;
        if conn.closed.load(Ordering::SeqCst) {
            return Err(String::from("the TLS connection is closed"));
        }
        let mut bytes = Vec::new();
        loop {
            let buf = reader
                .stream
                .fill_buf()
                .await
                .map_err(|error| held.masked(&format!("TLS read failed: {error}")))?;
            if buf.is_empty() {
                break;
            }
            let newline = buf.iter().position(|byte| *byte == b'\n');
            let take = match newline {
                Some(pos) => pos + 1,
                None => buf.len(),
            };
            if bytes.len() + take > MAX_LINE_BYTES {
                return Err(format!("a TLS line is longer than {MAX_LINE_BYTES} bytes"));
            }
            let prev = self.total_read.fetch_add(take, Ordering::SeqCst);
            if prev.saturating_add(take) > MAX_TOTAL_READ {
                return Err(format!(
                    "a connector reads at most {MAX_TOTAL_READ} TLS bytes a run"
                ));
            }
            bytes.extend_from_slice(&buf[..take]);
            reader.stream.consume(take);
            if newline.is_some() {
                break;
            }
        }
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        screen_raw_bytes(&mut reader.overlap, &bytes, &conn.host, held)?;
        if bytes.ends_with(b"\n") {
            bytes.pop();
            if bytes.ends_with(b"\r") {
                bytes.pop();
            }
        }
        let chunk = String::from_utf8_lossy(&bytes).into_owned();
        let shown = held.screen(&chunk, &conn.host)?;
        Ok(from_json(&json!(shown)))
    }

    pub(crate) async fn read_exact(&self, args: &[Value], held: &Held) -> Result<Value, String> {
        if let Some(reason) = held.tainted() {
            return Err(reason);
        }
        let conn = self.conn(args)?;
        if conn.closed.load(Ordering::SeqCst) {
            return Err(String::from("the TLS connection is closed"));
        }
        let count_f = args.get(1).map(number).unwrap_or(-1.0);
        if count_f < 1.0 || count_f.fract() != 0.0 || count_f > MAX_EXACT_BYTES as f64 {
            return Err(format!(
                "readExact takes an integer between 1 and {MAX_EXACT_BYTES}"
            ));
        }
        let count = count_f as usize;
        let prev = self.total_read.fetch_add(count, Ordering::SeqCst);
        if prev.saturating_add(count) > MAX_TOTAL_READ {
            return Err(format!(
                "a connector reads at most {MAX_TOTAL_READ} TLS bytes a run"
            ));
        }
        let mut reader = conn.reader.lock().await;
        if conn.closed.load(Ordering::SeqCst) {
            return Err(String::from("the TLS connection is closed"));
        }
        let mut bytes = vec![0_u8; count];
        reader
            .stream
            .read_exact(&mut bytes)
            .await
            .map_err(|error| held.masked(&format!("TLS readExact failed: {error}")))?;
        screen_raw_bytes(&mut reader.overlap, &bytes, &conn.host, held)?;
        let chunk = String::from_utf8_lossy(&bytes).into_owned();
        let shown = held.screen(&chunk, &conn.host)?;
        Ok(from_json(&json!(shown)))
    }

    pub(crate) fn close(&self, args: &[Value]) -> Result<Value, String> {
        let id = conn_id(args)?;
        let mut conns = locked(&self.conns);
        let slot = conns
            .get_mut(id)
            .ok_or_else(|| String::from("not a TLS connection of this run"))?;
        if let Some(conn) = slot.take() {
            conn.closed.store(true, Ordering::SeqCst);
        }
        Ok(Value::Null)
    }

    fn conn(&self, args: &[Value]) -> Result<Arc<TlsConn>, String> {
        let id = conn_id(args)?;
        let conns = locked(&self.conns);
        conns
            .get(id)
            .and_then(Option::as_ref)
            .cloned()
            .ok_or_else(|| String::from("the TLS connection is closed"))
    }
}

fn conn_id(args: &[Value]) -> Result<usize, String> {
    let id = args.first().map(number).unwrap_or(-1.0);
    if id < 0.0 || id.fract() != 0.0 {
        return Err(String::from("not a TLS connection of this run"));
    }
    Ok(id as usize)
}

fn screen_raw_bytes(
    overlap: &mut Vec<u8>,
    raw: &[u8],
    host: &str,
    held: &Held,
) -> Result<(), String> {
    let mut combined = Vec::with_capacity(overlap.len() + raw.len());
    combined.extend_from_slice(overlap);
    combined.extend_from_slice(raw);
    held.screen_bytes(&combined, host)?;
    let keep = OVERLAP_FLOOR.max(held.max_vault_form_len(host));
    if combined.len() <= keep {
        *overlap = combined;
    } else {
        *overlap = combined[combined.len() - keep..].to_vec();
    }
    Ok(())
}

#[cfg(test)]
#[path = "tls.test.rs"]
mod tests;
