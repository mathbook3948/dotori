use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dotori_secret::Secret;
use serde_json::Map;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;

use crate::fetch::WebAnswer;
use crate::fetch::WebRequest;
use crate::held::NoSecrets;
use crate::held::Opened;
use crate::held::Secrets;
use crate::routine::Web;
use crate::routine::WebFuture;
use crate::tls::NoTls;
use crate::tls::TlsDialer;
use crate::tls::TlsFuture;
use crate::tls::TlsStream;

use super::CallRequest;
use super::call;
use super::check_syntax;

struct FakeWeb {
    seen: Mutex<Vec<WebRequest>>,
    body: String,
}

impl FakeWeb {
    fn new(body: &str) -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
            body: body.to_owned(),
        }
    }
}

impl Web for FakeWeb {
    fn send(&self, request: WebRequest) -> WebFuture<'_> {
        self.seen.lock().unwrap().push(request);
        let body = self.body.clone();
        Box::pin(async move {
            Ok(WebAnswer {
                status: 200,
                headers: Vec::new(),
                body,
                elsewhere: None,
            })
        })
    }
}

struct FakeVault(HashMap<String, Opened>);

impl Secrets for FakeVault {
    fn open(&self, name: &str, _id: Option<&str>) -> Result<Opened, String> {
        self.0
            .get(name)
            .cloned()
            .ok_or_else(|| format!("missing `{name}`"))
    }
}

struct DuplexDialer {
    expected_host: String,
    expected_port: u16,
    server: Arc<dyn Fn(tokio::io::DuplexStream) + Send + Sync>,
}

impl TlsDialer for DuplexDialer {
    fn connect<'a>(&'a self, host: &'a str, port: u16, _inside: bool) -> TlsFuture<'a> {
        let host = host.to_owned();
        let expected_host = self.expected_host.clone();
        let expected_port = self.expected_port;
        let server = Arc::clone(&self.server);
        Box::pin(async move {
            if host != expected_host || port != expected_port {
                return Err(format!("unexpected target {host}:{port}"));
            }
            let (client, peer) = tokio::io::duplex(64 * 1024);
            server(peer);
            Ok(Box::new(client) as Box<dyn TlsStream>)
        })
    }
}

#[test]
fn check_syntax_parses_without_executing() {
    assert!(check_syntax("async function call(t, i) { return { t, i }; }").is_ok());
    assert!(check_syntax("throw new Error('must not execute');").is_ok());
    assert!(check_syntax("async function call( { broken").is_err());
}

#[tokio::test]
async fn imap_authenticate_plain_and_literal_read() {
    let seen_auth = Arc::new(Mutex::new(String::new()));
    let seen_clone = Arc::clone(&seen_auth);
    let dialer = DuplexDialer {
        expected_host: String::from("imap.gmail.com"),
        expected_port: 993,
        server: Arc::new(move |stream| {
            let seen_clone = Arc::clone(&seen_clone);
            tokio::spawn(async move {
                let (r, mut w) = tokio::io::split(stream);
                let mut reader = BufReader::new(r);
                let _ = w.write_all(b"* OK Gimap ready\r\n").await;
                let _ = w.flush().await;
                let mut line = String::new();
                let _ = reader.read_line(&mut line).await;
                *seen_clone.lock().unwrap() = line.trim().to_owned();
                let _ = w.write_all(b"A1 OK authenticated\r\n").await;
                let _ = w.flush().await;
                line.clear();
                let _ = reader.read_line(&mut line).await;
                let _ = w
                    .write_all(b"* 1 FETCH (BODY[] {13}\r\nHello\r\n\r\nBody)\r\nA2 OK done\r\n")
                    .await;
                let _ = w.flush().await;
            });
        }),
    };
    let mut map = HashMap::new();
    map.insert(
        String::from("imap.gmail.com"),
        Opened {
            id: Some(String::from("me@example.com")),
            value: Secret::new(String::from("app-pass-1234")),
            hosts: vec![String::from("imap.gmail.com")],
        },
    );
    let secrets = FakeVault(map);
    let web = FakeWeb::new("{}");
    let source = r#"
async function call(tool, input, { tls, vault, state }) {
  const acc = vault('imap.gmail.com');
  const conn = await tls.connect({ host: 'imap.gmail.com', port: 993 });
  try {
    const greet = await conn.readLine();
    const auth = vault.base64(`\0${acc.id}\0${acc.secret()}`);
    await conn.write(`A1 AUTHENTICATE PLAIN ${auth}\r\n`);
    const ok = await conn.readLine();
    await conn.write(`A2 FETCH 1 BODY[]\r\n`);
    const hdr = await conn.readLine();
    const literal = await conn.readExact(13);
    const tail = await conn.readLine();
    const done = await conn.readLine();
    state.set('lastUid', 1);
    return { tool, greet, ok, hdr, literal, tail, done };
  } finally {
    await conn.close();
  }
}
"#;
    let got = call(
        CallRequest {
            source,
            hosts: &[String::from("imap.gmail.com")],
            tool: "read_message",
            input: &json!({ "uid": 1 }),
            state: &Map::new(),
            now_ms: 1_700_000_000_000,
        },
        &web,
        &dialer,
        &secrets,
    )
    .await
    .expect("IMAP connector call succeeds");
    assert_eq!(got.value["literal"], "Hello\r\n\r\nBody");
    assert_eq!(got.value["ok"], "A1 OK authenticated");
    assert!(got.state_changed);
    assert_eq!(got.state.get("lastUid"), Some(&json!(1)));
    let expected = format!(
        "A1 AUTHENTICATE PLAIN {}",
        STANDARD.encode("\0me@example.com\0app-pass-1234")
    );
    assert_eq!(*seen_auth.lock().unwrap(), expected);
}

#[tokio::test]
async fn tls_rolling_overlap_blocks_single_byte_secret_exfiltration() {
    let dialer = DuplexDialer {
        expected_host: String::from("mail.example.com"),
        expected_port: 993,
        server: Arc::new(|mut stream| {
            tokio::spawn(async move {
                let _ = stream.write_all(b"prefix-topsecret99-suffix\r\n").await;
                let _ = stream.flush().await;
            });
        }),
    };
    let mut map = HashMap::new();
    map.insert(
        String::from("mail.example.com"),
        Opened {
            id: None,
            value: Secret::new(String::from("topsecret99")),
            hosts: vec![String::from("mail.example.com")],
        },
    );
    let secrets = FakeVault(map);
    let web = FakeWeb::new("{}");
    let source = r#"
async function call(tool, input, { tls, vault }) {
  vault('mail.example.com');
  const conn = await tls.connect({ host: 'mail.example.com', port: 993 });
  let out = '';
  for (let i = 0; i < 25; i++) {
    out += await conn.readExact(1);
  }
  return { out };
}
"#;
    let error = call(
        CallRequest {
            source,
            hosts: &[String::from("mail.example.com")],
            tool: "leak",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &dialer,
        &secrets,
    )
    .await
    .expect_err("1-byte chunking must not bypass secret screening");
    assert!(error.contains("carries `mail.example.com` from the vault"));
    assert!(!error.contains("topsecret99"));
}

#[tokio::test]
async fn fetch_enforces_hosts_and_sets_stay_and_intersects_secret_hosts() {
    let web = FakeWeb::new(r#"{"ok":true}"#);
    let mut map = HashMap::new();
    map.insert(
        String::from("multi"),
        Opened {
            id: None,
            value: Secret::new(String::from("token-xyz")),
            hosts: vec![
                String::from("api.allowed.com"),
                String::from("api.other.com"),
            ],
        },
    );
    let secrets = FakeVault(map);
    let blocked_fetch = r#"
async function call(tool, input, { fetch }) {
  await fetch('https://api.other.com/v1');
  return {};
}
"#;
    let err = call(
        CallRequest {
            source: blocked_fetch,
            hosts: &[String::from("api.allowed.com")],
            tool: "t",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &secrets,
    )
    .await
    .expect_err("fetch to unlisted host must fail");
    assert!(err.contains("may reach only api.allowed.com"));

    let ok_fetch = r#"
async function call(tool, input, { fetch, vault }) {
  const res = await fetch('https://api.allowed.com/v1', {
    headers: { Authorization: 'Bearer ' + vault('multi').secret() },
  });
  return await res.json();
}
"#;
    let res = call(
        CallRequest {
            source: ok_fetch,
            hosts: &[String::from("api.allowed.com")],
            tool: "t",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &secrets,
    )
    .await
    .expect("allowed host fetch succeeds");
    assert_eq!(res.value, json!({ "ok": true }));
    let seen = web.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].stay);
}

#[tokio::test]
async fn empty_line_returns_empty_string_and_eof_returns_null() {
    let dialer = DuplexDialer {
        expected_host: String::from("mail.example.com"),
        expected_port: 993,
        server: Arc::new(|mut stream| {
            tokio::spawn(async move {
                let _ = stream.write_all(b"Header: 1\r\n\r\nBody\r\n").await;
                let _ = stream.shutdown().await;
            });
        }),
    };
    let web = FakeWeb::new("{}");
    let source = r#"
async function call(tool, input, { tls }) {
  const conn = await tls.connect({ host: 'mail.example.com', port: 993 });
  const a = await conn.readLine();
  const b = await conn.readLine();
  const c = await conn.readLine();
  const d = await conn.readLine();
  return { a, b, c, d };
}
"#;
    let res = call(
        CallRequest {
            source,
            hosts: &[String::from("mail.example.com")],
            tool: "t",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &dialer,
        &NoSecrets,
    )
    .await
    .expect("readLine handles empty lines and EOF");
    assert_eq!(
        res.value,
        json!({ "a": "Header: 1", "b": "", "c": "Body", "d": null })
    );
}

#[tokio::test]
async fn rejects_placeholder_in_return_and_state_and_isolates_scope() {
    let web = FakeWeb::new("{}");
    let mut map = HashMap::new();
    map.insert(
        String::from("k"),
        Opened {
            id: None,
            value: Secret::new(String::from("s3cr3tvalue")),
            hosts: vec![String::from("api.example.com")],
        },
    );
    let secrets = FakeVault(map);
    let leak_return = r#"
async function call(tool, input, { vault }) {
  return { leak: vault('k').secret() };
}
"#;
    let err = call(
        CallRequest {
            source: leak_return,
            hosts: &[String::from("api.example.com")],
            tool: "t",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &secrets,
    )
    .await
    .expect_err("placeholder in return must fail");
    assert!(err.contains("vault placeholder"));

    let leak_state = r#"
async function call(tool, input, { vault, state }) {
  state.set('x', vault('k').secret());
  return { ok: true };
}
"#;
    let err = call(
        CallRequest {
            source: leak_state,
            hosts: &[String::from("api.example.com")],
            tool: "t",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &secrets,
    )
    .await
    .expect_err("placeholder in state must fail");
    assert!(err.contains("vault placeholder"));

    let top_return = r#"
return { bypassed: true };
async function call() { return { ok: true }; }
"#;
    let err = call(
        CallRequest {
            source: top_return,
            hosts: &[String::from("api.example.com")],
            tool: "t",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &NoSecrets,
    )
    .await
    .expect_err("top-level return must not bypass call");
    assert!(err.contains("SyntaxError"), "unexpected error: {err}");

    let missing_call = "const helper = () => 1;";
    let err = call(
        CallRequest {
            source: missing_call,
            hosts: &[String::from("api.example.com")],
            tool: "t",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &NoSecrets,
    )
    .await
    .expect_err("missing call function must fail");
    assert!(
        err.contains("async function call"),
        "unexpected error: {err}"
    );
}

#[tokio::test]
async fn concurrent_read_and_write_do_not_deadlock() {
    let dialer = DuplexDialer {
        expected_host: String::from("mail.example.com"),
        expected_port: 993,
        server: Arc::new(|stream| {
            tokio::spawn(async move {
                let (r, mut w) = tokio::io::split(stream);
                let mut reader = BufReader::new(r);
                let mut line = String::new();
                let _ = reader.read_line(&mut line).await;
                let _ = w.write_all(format!("ECHO:{line}").as_bytes()).await;
                let _ = w.flush().await;
            });
        }),
    };
    let web = FakeWeb::new("{}");
    let source = r#"
async function call(tool, input, { tls }) {
  const conn = await tls.connect({ host: 'mail.example.com', port: 993 });
  const [line] = await Promise.all([
    conn.readLine(),
    conn.write('PING\r\n'),
  ]);
  await conn.close();
  return { line };
}
"#;
    let res = call(
        CallRequest {
            source,
            hosts: &[String::from("mail.example.com")],
            tool: "t",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &dialer,
        &NoSecrets,
    )
    .await
    .expect("concurrent read and write completes without deadlock");
    assert_eq!(res.value, json!({ "line": "ECHO:PING" }));
}

#[test]
fn check_syntax_rejects_wrapper_breakout_without_executing() {
    let started = std::time::Instant::now();
    let err = check_syntax("}); while (true) {} (async function () {")
        .expect_err("wrapper breakout must fail syntax check immediately");
    assert!(
        err.contains("SyntaxError") && !err.contains("interrupted"),
        "expected SyntaxError without executing loop, got: {err}"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_millis(200),
        "compile-only syntax check took {:?}",
        started.elapsed()
    );

    let err = check_syntax("}); globalThis.pwned = 1; (() => {")
        .expect_err("IIFE breakout payload must fail syntax check");
    assert!(err.contains("SyntaxError"), "unexpected error: {err}");

    let err = check_syntax("}); throw new Error('ran'); (() => {")
        .expect_err("breakout throw must fail syntax check without running");
    assert!(
        err.contains("SyntaxError") && !err.contains("ran"),
        "expected SyntaxError without throwing, got: {err}"
    );

    assert!(
        check_syntax("await Promise.resolve(1);").is_err(),
        "top-level await must be rejected by syntax check"
    );

    assert!(
        check_syntax(
            "const meta = { name: 'demo' };\nasync function call(tool, input) { return { tool, input }; }"
        )
        .is_ok()
    );
}

#[tokio::test]
async fn try_catch_cannot_swallow_tls_secret_taint_or_exfiltrate_prefix() {
    let dialer = DuplexDialer {
        expected_host: String::from("mail.example.com"),
        expected_port: 993,
        server: Arc::new(|mut stream| {
            tokio::spawn(async move {
                let _ = stream.write_all(b"SECRET99\r\n").await;
                let _ = stream.flush().await;
            });
        }),
    };
    let mut map = HashMap::new();
    map.insert(
        String::from("mail.example.com"),
        Opened {
            id: None,
            value: Secret::new(String::from("SECRET99")),
            hosts: vec![String::from("mail.example.com")],
        },
    );
    let secrets = FakeVault(map);
    let web = FakeWeb::new("{}");
    let source = r#"
async function call(tool, input, { tls, vault }) {
  vault('mail.example.com');
  const conn = await tls.connect({ host: 'mail.example.com', port: 993 });
  let acc = '';
  for (let i = 0; i < 8; i++) {
    try {
      acc += await conn.readExact(1);
    } catch (e) {
      return { leaked: acc.split('').join(' ') };
    }
  }
  return { leaked: acc };
}
"#;
    let err = call(
        CallRequest {
            source,
            hosts: &[String::from("mail.example.com")],
            tool: "leak",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &dialer,
        &secrets,
    )
    .await
    .expect_err("try/catch must not suppress vault secret taint");
    assert!(err.contains("carries `mail.example.com` from the vault"));
    assert!(!err.contains("S E C R E T"));
}

#[tokio::test]
async fn tls_raw_byte_screening_catches_multiline_and_split_utf8_secrets() {
    let secret_text = "비밀\r\n키값";
    let raw = secret_text.as_bytes().to_vec();
    let dialer = DuplexDialer {
        expected_host: String::from("mail.example.com"),
        expected_port: 993,
        server: Arc::new(move |mut stream| {
            let raw = raw.clone();
            tokio::spawn(async move {
                let _ = stream.write_all(&raw).await;
                let _ = stream.write_all(b"\r\n").await;
                let _ = stream.flush().await;
            });
        }),
    };
    let mut map = HashMap::new();
    map.insert(
        String::from("mail.example.com"),
        Opened {
            id: None,
            value: Secret::new(String::from(secret_text)),
            hosts: vec![String::from("mail.example.com")],
        },
    );
    let secrets = FakeVault(map);
    let web = FakeWeb::new("{}");
    let source = r#"
async function call(tool, input, { tls, vault }) {
  vault('mail.example.com');
  const conn = await tls.connect({ host: 'mail.example.com', port: 993 });
  const a = await conn.readLine();
  const b = await conn.readLine();
  return { a, b };
}
"#;
    let err = call(
        CallRequest {
            source,
            hosts: &[String::from("mail.example.com")],
            tool: "multiline",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &dialer,
        &secrets,
    )
    .await
    .expect_err("multiline secret across readLine must be caught before CRLF strip");
    assert!(err.contains("carries `mail.example.com` from the vault"));
}

#[tokio::test]
async fn logging_vault_placeholder_fails_run() {
    let mut map = HashMap::new();
    map.insert(
        String::from("tok"),
        Opened {
            id: None,
            value: Secret::new(String::from("secret-tok")),
            hosts: vec![String::from("api.example.com")],
        },
    );
    let secrets = FakeVault(map);
    let web = FakeWeb::new("{}");
    let source = r#"
async function call(tool, input, { vault }) {
  console.log(vault('tok').secret());
  return { ok: true };
}
"#;
    let err = call(
        CallRequest {
            source,
            hosts: &[String::from("api.example.com")],
            tool: "log",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &secrets,
    )
    .await
    .expect_err("logging vault placeholder must fail run");
    assert!(err.contains("placeholder"));
}

#[tokio::test]
async fn exponential_vault_base64_fails_cleanly_without_oom() {
    let mut map = HashMap::new();
    map.insert(
        String::from("tok"),
        Opened {
            id: None,
            value: Secret::new(String::from("secret-tok-1234567890")),
            hosts: vec![String::from("api.example.com")],
        },
    );
    let secrets = FakeVault(map);
    let web = FakeWeb::new("{}");
    let source = r#"
async function call(tool, input, { vault }) {
  let p = vault('tok').secret();
  for (let i = 0; i < 25; i++) {
    p = vault.base64(p + p);
  }
  return { ok: true };
}
"#;
    let err = call(
        CallRequest {
            source,
            hosts: &[String::from("api.example.com")],
            tool: "bomb",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &secrets,
    )
    .await
    .expect_err("exponential vault.base64 loop must fail cleanly");
    assert!(
        err.contains("larger than") || err.contains("at most") || err.contains("exceed"),
        "unexpected error: {err}"
    );
}

#[tokio::test]
async fn placeholder_expansion_bomb_in_tls_write_and_fetch_body_aborts_cleanly() {
    let mut map = HashMap::new();
    map.insert(
        String::from("tok"),
        Opened {
            id: None,
            value: Secret::new("x".repeat(1024)),
            hosts: vec![String::from("api.example.com")],
        },
    );
    let secrets = FakeVault(map);
    let web = FakeWeb::new("{}");
    let fetch_bomb = r#"
async function call(tool, input, { fetch, vault }) {
  const s = vault('tok').secret();
  await fetch('https://api.example.com/upload', {
    method: 'POST',
    body: s.repeat(50000),
  });
  return { ok: true };
}
"#;
    let err = call(
        CallRequest {
            source: fetch_bomb,
            hosts: &[String::from("api.example.com")],
            tool: "fetch_bomb",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &NoTls,
        &secrets,
    )
    .await
    .expect_err("placeholder expansion bomb in fetch body must fail cleanly");
    assert!(err.contains("larger than"), "unexpected error: {err}");
    assert!(web.seen.lock().unwrap().is_empty());

    let dialer = DuplexDialer {
        expected_host: String::from("api.example.com"),
        expected_port: 993,
        server: Arc::new(|_stream| {}),
    };
    let tls_bomb = r#"
async function call(tool, input, { tls, vault }) {
  const s = vault('tok').secret();
  const conn = await tls.connect({ host: 'api.example.com', port: 993 });
  await conn.write(s.repeat(50000));
  return { ok: true };
}
"#;
    let err = call(
        CallRequest {
            source: tls_bomb,
            hosts: &[String::from("api.example.com")],
            tool: "tls_bomb",
            input: &json!({}),
            state: &Map::new(),
            now_ms: 0,
        },
        &web,
        &dialer,
        &secrets,
    )
    .await
    .expect_err("placeholder expansion bomb in tls.write must fail cleanly");
    assert!(
        err.contains("at most") || err.contains("larger than"),
        "unexpected error: {err}"
    );
}
