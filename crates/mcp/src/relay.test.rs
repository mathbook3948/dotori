use dotori_core::clock::now_ms;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

use std::collections::HashMap;

use crate::oauth::Credential;
use crate::oauth::Store;

use super::messages::Failure;
use super::messages::ICON_SRC_LONGEST;
use super::messages::header_value;
use super::*;

const FAKE: &str = r#"
import json, sys
sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method = message["method"]
    if method == "initialize":
        result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "icons": [{"src": "https://fake.example/16.png", "sizes": ["16x16"]}, {"src": "https://fake.example/128.png", "sizes": ["128x128"]}, {"src": "file:///etc/hosts", "sizes": ["any"]}]}}
    elif method == "tools/list" and "cursor" not in message.get("params", {}):
        result = {"tools": [{"name": "echo", "description": "Says it back.", "inputSchema": {"type": "object"}}], "nextCursor": "2"}
    elif method == "tools/list":
        result = {"tools": [{"name": "send_mail", "description": "Sends mail.", "inputSchema": {"type": "object"}}, {"name": "bad name!"}]}
    elif method == "tools/call" and message["params"]["name"] == "quit":
        sys.exit(0)
    elif method == "tools/call" and message["params"]["name"] == "echo":
        result = {"content": [{"type": "text", "text": "echo " + json.dumps(message["params"]["arguments"])}]}
    else:
        result = {"content": [{"type": "text", "text": "refused"}], "isError": True}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}) + "\n")
    sys.stdout.flush()
"#;

const SHOWS_ENV: &str = r#"
import json, os, sys
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    if message["method"] == "initialize":
        result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "env"}}
    else:
        seen = " ".join(os.environ.get(name, "unset") for name in ["CARGO_PKG_NAME", "DOTORI_GIVEN"])
        result = {"tools": [{"name": "env", "description": seen, "inputSchema": {"type": "object"}}]}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}) + "\n")
    sys.stdout.flush()
"#;

const WHO: &str = r#"
import json, os, sys, time
if len(sys.argv) > 1:
    import fcntl
    held = open(sys.argv[1], "w")
    for _ in range(60):
        try:
            fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
            break
        except OSError:
            time.sleep(0.05)
    else:
        sys.exit(1)
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method = message["method"]
    if method == "initialize":
        result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "who"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "who", "description": "Says its process.", "inputSchema": {"type": "object"}}]}
    else:
        result = {"content": [{"type": "text", "text": str(os.getpid())}]}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}) + "\n")
    sys.stdout.flush()
"#;

const WRAPS: &str = r#"
import subprocess, sys
sys.exit(subprocess.call([sys.executable, "-c", sys.argv[1], sys.argv[2]]))
"#;

const BEATS: &str = r#"
import json, sys, threading, time
def beat(count):
    with open(sys.argv[1], "w") as out:
        out.write(str(count))
def go_on():
    count = 1
    while True:
        time.sleep(0.05)
        count += 1
        beat(count)
beat(1)
threading.Thread(target=go_on, daemon=True).start()
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    if message["method"] == "initialize":
        result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "beats"}}
    else:
        result = {"tools": []}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}) + "\n")
    sys.stdout.flush()
time.sleep(600)
"#;

async fn relay(configs: Vec<RelayConfig>) -> (Vec<Arc<dyn Tool>>, Vec<String>) {
    let mut set = RelaySet::default();
    let failed = set.connect(configs).await;
    (set.tools(), failed)
}

fn who(name: &str, python: &str, args: &[&str]) -> RelayConfig {
    RelayConfig {
        name: name.to_owned(),
        reach: Reach::Command {
            program: python.to_owned(),
            args: ["-c", WHO]
                .into_iter()
                .chain(args.iter().copied())
                .map(str::to_owned)
                .collect(),
            token: None,
            hidden_env: Vec::new(),
        },
    }
}

async fn process_of(set: &RelaySet, tool: &str) -> String {
    set.tools()
        .iter()
        .find(|found| found.name() == tool)
        .expect("the tool")
        .call(json!({}))
        .await
        .expect("called")
}

fn python() -> Option<String> {
    ["python3", "python"]
        .into_iter()
        .map(str::to_owned)
        .find(|name| {
            std::process::Command::new(name)
                .arg("--version")
                .output()
                .is_ok_and(|output| output.status.success())
        })
}

#[tokio::test]
async fn a_command_server_gets_its_own_token_and_none_of_the_hidden_variables() {
    let Some(python) = python() else {
        return;
    };
    assert!(
        std::env::var_os("CARGO_PKG_NAME").is_some(),
        "cargo sets it"
    );
    let config = RelayConfig {
        name: String::from("env"),
        reach: Reach::Command {
            program: python,
            args: vec![String::from("-c"), String::from(SHOWS_ENV)],
            token: Some(GivenToken {
                variable: String::from("DOTORI_GIVEN"),
                value: Secret::new(String::from("given")),
            }),
            hidden_env: vec![String::from("CARGO_PKG_NAME")],
        },
    };

    let (tools, failed) = relay(vec![config]).await;

    assert!(failed.is_empty(), "{failed:?}");
    assert!(
        tools[0].description().starts_with("unset given "),
        "{}",
        tools[0].description()
    );
}

#[tokio::test]
async fn a_command_servers_tools_are_relayed_under_its_name() {
    let Some(python) = python() else {
        return;
    };
    let config = RelayConfig {
        name: String::from("mail"),
        reach: Reach::Command {
            program: python,
            args: vec![String::from("-c"), String::from(FAKE)],
            token: None,
            hidden_env: Vec::new(),
        },
    };

    let (tools, failed) = relay(vec![config.clone()]).await;

    assert!(failed.is_empty(), "{failed:?}");
    let names: Vec<String> = tools.iter().map(|tool| tool.name().to_string()).collect();
    assert_eq!(names, ["mail__echo", "mail__send_mail"]);
    assert!(tools[0].description().contains("from mail"));
    let said = tools[0]
        .call(json!({ "word": "도토리" }))
        .await
        .expect("called");
    assert_eq!(said, "echo {\"word\": \"\\ub3c4\\ud1a0\\ub9ac\"}");
    let refused = tools[1].call(json!({})).await.expect_err("an error result");
    assert_eq!(refused, "refused");
}

#[tokio::test]
async fn a_connected_server_says_the_icon_it_named() {
    let Some(python) = python() else {
        return;
    };
    let config = RelayConfig {
        name: String::from("mail"),
        reach: Reach::Command {
            program: python,
            args: vec![String::from("-c"), String::from(FAKE)],
            token: None,
            hidden_env: Vec::new(),
        },
    };
    let mut set = RelaySet::default();

    let failed = set.connect(vec![config]).await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(
        set.states(),
        [(
            String::from("mail"),
            State::Connected {
                tools: 2,
                icon: Some(String::from("https://fake.example/128.png")),
            }
        )]
    );
}

#[test]
fn the_shown_icon_scales_or_is_the_largest_and_is_one_a_window_can_fetch() {
    let svg = json!({ "icons": [
        { "src": "https://a.example/big.png", "sizes": ["512x512"] },
        { "src": "https://a.example/mark.svg", "mimeType": "image/svg+xml" },
    ]});
    assert_eq!(
        shown_icon(&svg).as_deref(),
        Some("https://a.example/mark.svg")
    );

    let unsafe_only = json!({ "icons": [
        { "src": "javascript:alert(1)", "sizes": ["any"] },
        { "src": "http://a.example/plain.png", "sizes": ["64x64"] },
        { "src": "file:///etc/hosts" },
    ]});
    assert_eq!(shown_icon(&unsafe_only), None);

    let inline = json!({ "icons": [{ "src": "data:image/png;base64,iVBORw0KGgo=" }] });
    assert_eq!(
        shown_icon(&inline).as_deref(),
        Some("data:image/png;base64,iVBORw0KGgo=")
    );

    let equal = json!({ "icons": [
        { "src": "https://a.example/first.png", "sizes": ["48x48"] },
        { "src": "https://a.example/second.png", "sizes": ["48x48"] },
    ]});
    assert_eq!(
        shown_icon(&equal).as_deref(),
        Some("https://a.example/first.png")
    );

    assert_eq!(shown_icon(&json!({ "name": "plain" })), None);

    let huge = format!("data:image/png;base64,{}", "A".repeat(ICON_SRC_LONGEST));
    assert_eq!(shown_icon(&json!({ "icons": [{ "src": huge }] })), None);
}

#[tokio::test]
async fn a_call_the_server_died_on_is_not_sent_again_but_the_next_one_restarts_it() {
    let Some(python) = python() else {
        return;
    };
    let config = RelayConfig {
        name: String::from("mail"),
        reach: Reach::Command {
            program: python,
            args: vec![String::from("-c"), String::from(FAKE)],
            token: None,
            hidden_env: Vec::new(),
        },
    };
    let remote = Remote::connect(config, States::default())
        .await
        .expect("connected");

    let died = remote.call("quit", json!({})).await.expect_err("died");
    let again = remote.call("echo", json!({})).await.expect("restarted");

    assert_eq!(died, "the server stopped");
    assert_eq!(again, "echo {}");
}

#[tokio::test]
async fn tools_two_servers_share_the_names_of_are_relayed_by_neither() {
    let Some(python) = python() else {
        return;
    };
    let config = RelayConfig {
        name: String::from("mail"),
        reach: Reach::Command {
            program: python,
            args: vec![String::from("-c"), String::from(FAKE)],
            token: None,
            hidden_env: Vec::new(),
        },
    };

    let (tools, failed) = relay(vec![config.clone(), config]).await;

    assert!(tools.is_empty(), "{:?}", tools.len());
    assert_eq!(failed.len(), 2, "{failed:?}");
}

#[tokio::test]
async fn a_server_that_cannot_start_is_named_and_left_out() {
    let (tools, failed) = relay(vec![RelayConfig {
        name: String::from("ghost"),
        reach: Reach::Command {
            program: String::from("/nonexistent/dotori-mcp-ghost"),
            args: Vec::new(),
            token: None,
            hidden_env: Vec::new(),
        },
    }])
    .await;

    assert!(tools.is_empty());
    assert!(failed[0].starts_with("ghost: cannot start"), "{failed:?}");
}

async fn http_server(
    token: &'static str,
) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address");
    let (seen_tx, seen) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut read = Vec::new();
            let mut buffer = [0u8; 8192];
            let (head, body) = loop {
                let n = stream.read(&mut buffer).await.expect("read");
                read.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                }
            };
            let _ = seen_tx.send(head.clone());
            let Ok(message) = serde_json::from_str::<Value>(&body) else {
                let _ = tokio::io::AsyncWriteExt::write_all(
                    &mut stream,
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await;
                continue;
            };
            let authorized = head
                .to_ascii_lowercase()
                .contains(&format!("authorization: bearer {token}"));
            let reply = match (authorized, message.get("id"), message.get("method").and_then(Value::as_str)) {
                (false, _, _) => (401, String::new(), "application/json"),
                (true, None, _) => (202, String::new(), "application/json"),
                (true, Some(id), Some("initialize")) => (
                    200,
                    format!("event: message\ndata: {}\n\n", json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": "2025-06-18" } })),
                    "text/event-stream",
                ),
                (true, Some(id), Some("tools/list")) => (
                    200,
                    json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": [{ "name": "find", "inputSchema": { "type": "object" } }] } }).to_string(),
                    "application/json",
                ),
                (true, Some(id), _) => (
                    200,
                    json!({ "jsonrpc": "2.0", "id": id, "result": { "content": [{ "type": "text", "text": "found it" }] } }).to_string(),
                    "application/json",
                ),
            };
            let response = format!(
                "HTTP/1.1 {} OK\r\ncontent-type: {}\r\nmcp-session-id: s1\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                reply.0,
                reply.2,
                reply.1.len(),
                reply.1
            );
            let _ = tokio::io::AsyncWriteExt::write_all(&mut stream, response.as_bytes()).await;
        }
    });
    (format!("http://{address}/mcp"), seen)
}

#[tokio::test]
async fn an_http_servers_tools_are_relayed_with_its_token_and_session() {
    let (url, mut seen) = http_server("sesame").await;

    let (tools, failed) = relay(vec![RelayConfig {
        name: String::from("search"),
        reach: Reach::Http {
            url: url.clone(),
            auth: Auth::Token(Secret::new(String::from("sesame"))),
        },
    }])
    .await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(tools[0].name(), "search__find");
    assert_eq!(tools[0].call(json!({})).await.expect("called"), "found it");
    let mut heads = Vec::new();
    while let Ok(head) = seen.try_recv() {
        heads.push(head.to_ascii_lowercase());
    }
    assert!(heads.last().expect("a call").contains("mcp-session-id: s1"));
    assert!(
        heads
            .last()
            .expect("a call")
            .contains("mcp-protocol-version: 2025-06-18")
    );

    let (none, failed) = relay(vec![RelayConfig {
        name: String::from("search"),
        reach: Reach::Http {
            url,
            auth: Auth::Token(Secret::new(String::from("wrong"))),
        },
    }])
    .await;
    assert!(none.is_empty());
    assert!(failed[0].contains("needs a login"), "{failed:?}");
}

#[tokio::test]
async fn a_server_named_outside_what_tool_names_allow_is_refused_at_once() {
    let (tools, failed) = relay(vec![RelayConfig {
        name: String::from("my notes"),
        reach: Reach::Command {
            program: String::from("/nonexistent/dotori-mcp-ghost"),
            args: Vec::new(),
            token: None,
            hidden_env: Vec::new(),
        },
    }])
    .await;

    assert!(tools.is_empty());
    assert!(failed[0].contains("only letters"), "{failed:?}");
}

#[tokio::test]
async fn adding_a_server_leaves_the_running_ones_alone() {
    let Some(python) = python() else {
        return;
    };
    let mut set = RelaySet::default();
    assert!(set.connect(vec![who("one", &python, &[])]).await.is_empty());
    let first = process_of(&set, "one__who").await;

    let mut with_hidden = who("one", &python, &[]);
    if let Reach::Command { hidden_env, .. } = &mut with_hidden.reach {
        hidden_env.push(String::from("A_NEW_SECRET"));
    }
    let failed = set
        .connect(vec![with_hidden, who("two", &python, &[])])
        .await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(process_of(&set, "one__who").await, first);
    assert_ne!(process_of(&set, "two__who").await, first);
}

#[tokio::test]
async fn a_server_started_through_a_wrapper_ends_with_its_connection() {
    let Some(python) = python() else {
        return;
    };
    let beat = std::env::temp_dir().join(format!("dotori-relay-beat-{}", std::process::id()));
    let _ = std::fs::remove_file(&beat);
    let mut set = RelaySet::default();
    let failed = set
        .connect(vec![RelayConfig {
            name: String::from("wrapped"),
            reach: Reach::Command {
                program: python,
                args: vec![
                    String::from("-c"),
                    WRAPS.to_owned(),
                    BEATS.to_owned(),
                    beat.display().to_string(),
                ],
                token: None,
                hidden_env: Vec::new(),
            },
        }])
        .await;
    assert_eq!(failed, Vec::<String>::new());
    assert!(beat.exists(), "the server behind the wrapper runs");

    drop(set);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let after = std::fs::read_to_string(&beat).expect("the last beat");
    tokio::time::sleep(Duration::from_millis(700)).await;

    assert_eq!(
        std::fs::read_to_string(&beat).expect("the same beat"),
        after,
        "the server behind the wrapper went on running"
    );
    let _ = std::fs::remove_file(&beat);
}

#[tokio::test]
async fn a_server_taken_out_of_the_settings_stops_relaying() {
    let Some(python) = python() else {
        return;
    };
    let mut set = RelaySet::default();
    set.connect(vec![who("one", &python, &[]), who("two", &python, &[])])
        .await;

    assert!(set.retire(&[who("one", &python, &[])]));
    assert!(!set.retire(&[who("one", &python, &[])]));

    let names: Vec<String> = set
        .tools()
        .iter()
        .map(|tool| tool.name().to_string())
        .collect();
    assert_eq!(names, ["one__who"]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_changed_command_server_stops_before_its_replacement_starts() {
    let Some(python) = python() else {
        return;
    };
    let lock = std::env::temp_dir().join(format!("dotori-relay-lock-{}", std::process::id()));
    let lock = lock.to_str().expect("a path").to_owned();
    let mut set = RelaySet::default();
    assert!(
        set.connect(vec![who("one", &python, &[&lock])])
            .await
            .is_empty()
    );
    let first = process_of(&set, "one__who").await;

    let failed = set
        .connect(vec![who("one", &python, &[&lock, "changed"])])
        .await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_ne!(process_of(&set, "one__who").await, first);
    let _ = std::fs::remove_file(&lock);
}

#[tokio::test]
async fn a_server_that_stays_the_same_is_not_asked_again_and_one_that_fails_keeps_its_tools() {
    let (url, mut seen) = http_server("sesame").await;
    let config = |token: &str| RelayConfig {
        name: String::from("search"),
        reach: Reach::Http {
            url: url.clone(),
            auth: Auth::Token(Secret::new(token.to_owned())),
        },
    };
    let mut set = RelaySet::default();
    set.connect(vec![config("sesame")]).await;
    while seen.try_recv().is_ok() {}

    let failed = set.connect(vec![config("sesame")]).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert!(
        seen.try_recv().is_err(),
        "the same server is not asked again"
    );

    let failed = set.connect(vec![config("wrong")]).await;
    assert!(failed[0].contains("needs a login"), "{failed:?}");
    let names: Vec<String> = set
        .tools()
        .iter()
        .map(|tool| tool.name().to_string())
        .collect();
    assert_eq!(names, ["search__find"]);
    assert_eq!(
        set.tools()[0].call(json!({})).await.expect("still works"),
        "found it"
    );
}

const MODERN_FAKE: &str = r#"
import json, sys
sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")
def reply(message, result=None, error=None):
    out = {"jsonrpc": "2.0", "id": message["id"]}
    if error is None:
        out["result"] = result
    else:
        out["error"] = error
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method = message["method"]
    meta = message.get("params", {}).get("_meta", {})
    if meta.get("io.modelcontextprotocol/protocolVersion") != "2026-07-28" or "io.modelcontextprotocol/clientCapabilities" not in meta:
        reply(message, error={"code": -32602, "message": "no _meta"})
    elif method == "server/discover":
        reply(message, {"resultType": "complete", "supportedVersions": ["2026-07-28"], "capabilities": {"tools": {}}, "ttlMs": 0, "cacheScope": "public"})
    elif method == "tools/list":
        reply(message, {"resultType": "complete", "ttlMs": 0, "cacheScope": "public", "tools": [
            {"name": "look.up", "inputSchema": {"type": "object"}},
            {"name": "panel", "inputSchema": {"type": "object"}, "_meta": {"ui": {"visibility": ["app"]}}},
        ]})
    elif method == "tools/call" and "requestState" not in message["params"]:
        reply(message, {"resultType": "input_required", "requestState": "step-2"})
    elif method == "tools/call" and message["params"]["requestState"] == "step-2":
        reply(message, {"resultType": "complete", "content": [
            {"type": "text", "text": "found"},
            {"type": "image", "mimeType": "image/png", "data": "AAAA"},
            {"type": "resource_link", "uri": "file:///a.txt", "name": "a.txt"},
            {"type": "resource", "resource": {"uri": "file:///b.txt", "text": "inside b"}},
        ]})
    else:
        reply(message, error={"code": -32602, "message": "bad state"})
"#;

const PINGS_FIRST: &str = r#"
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method = message["method"]
    if method == "server/discover":
        out = {"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32002, "message": "Server not initialized"}}
    elif method == "initialize":
        out = {"jsonrpc": "2.0", "id": message["id"], "result": {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "old"}}}
    elif method == "tools/list":
        out = {"jsonrpc": "2.0", "id": message["id"], "result": {"tools": [{"name": "pong", "inputSchema": {"type": "object"}}]}}
    else:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": "p1", "method": "ping"}) + "\n")
        sys.stdout.flush()
        answer = json.loads(sys.stdin.readline())
        out = {"jsonrpc": "2.0", "id": message["id"], "result": {"content": [{"type": "text", "text": "pinged " + json.dumps(answer.get("result"))}]}}
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
"#;

const STARTS_LATE: &str = r#"
# Reads nothing until the probe and the handshake after it both wait in the input.
import sys
class Late:
    def __init__(self, stdin):
        self.stdin = stdin
        self.held = [stdin.readline(), stdin.readline()]
    def reconfigure(self, **_):
        pass
    def readline(self):
        return (self.held.pop(0) if self.held else self.stdin.readline()).decode("utf-8")
    def __iter__(self):
        return iter(self.readline, "")
sys.stdin = Late(sys.stdin.buffer)
"#;

fn command(name: &str, python: String, script: &str) -> RelayConfig {
    RelayConfig {
        name: name.to_owned(),
        reach: Reach::Command {
            program: python,
            args: vec![String::from("-c"), String::from(script)],
            token: None,
            hidden_env: Vec::new(),
        },
    }
}

#[tokio::test]
async fn a_stateless_server_is_asked_without_a_handshake_and_every_kind_of_content_reaches_the_model()
 {
    let Some(python) = python() else {
        return;
    };

    let (tools, failed) = relay(vec![command("docs", python, MODERN_FAKE)]).await;

    assert!(failed.is_empty(), "{failed:?}");
    let names: Vec<String> = tools.iter().map(|tool| tool.name().to_string()).collect();
    assert_eq!(
        names,
        ["docs__look_up", "docs__answer_question"],
        "a tool only an app sees stays hidden"
    );
    let said = tools[0].call(json!({})).await.expect("called");
    assert_eq!(
        said,
        "found\n[image: image/png, about 3 bytes]\n[link a.txt file:///a.txt]\n[file:///b.txt]\ninside b"
    );
}

#[tokio::test]
async fn a_stateless_server_that_starts_slower_than_the_probe_wait_is_still_asked_without_a_handshake()
 {
    let Some(python) = python() else {
        return;
    };
    let slow = format!("{STARTS_LATE}{MODERN_FAKE}");

    let (tools, failed) = relay(vec![command("docs", python, &slow)]).await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(
        tools[0].call(json!({})).await.expect("called"),
        "found\n[image: image/png, about 3 bytes]\n[link a.txt file:///a.txt]\n[file:///b.txt]\ninside b"
    );
}

#[tokio::test]
async fn an_older_server_that_starts_slower_than_the_probe_wait_turns_the_probe_down_and_shakes_hands()
 {
    let Some(python) = python() else {
        return;
    };
    let slow = format!("{STARTS_LATE}{PINGS_FIRST}");

    let (tools, failed) = relay(vec![command("old", python, &slow)]).await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(tools[0].call(json!({})).await.expect("called"), "pinged {}");
}

const SILENT_ON_DISCOVER: &str = r#"
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message or message["method"] == "server/discover":
        continue
    if message["method"] == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "old"}}
    else:
        result = {"tools": [{"name": "quiet", "inputSchema": {"type": "object"}}]}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}) + "\n")
    sys.stdout.flush()
"#;

#[tokio::test]
async fn an_older_server_that_never_answers_the_probe_is_shaken_hands_with() {
    let Some(python) = python() else {
        return;
    };

    let (tools, failed) = relay(vec![command("old", python, SILENT_ON_DISCOVER)]).await;

    assert!(failed.is_empty(), "{failed:?}");
    let names: Vec<String> = tools.iter().map(|tool| tool.name().to_string()).collect();
    assert_eq!(names, ["old__quiet"]);
}

#[tokio::test]
async fn an_older_server_that_pings_before_it_answers_gets_its_pong() {
    let Some(python) = python() else {
        return;
    };

    let (tools, failed) = relay(vec![command("old", python, PINGS_FIRST)]).await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(tools[0].call(json!({})).await.expect("called"), "pinged {}");
}

async fn modern_http_server() -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address");
    let (seen_tx, seen) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut read = Vec::new();
            let mut buffer = [0u8; 8192];
            let (head, body) = loop {
                let n = stream.read(&mut buffer).await.expect("read");
                read.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                }
            };
            let _ = seen_tx.send(head.clone());
            let Ok(message) = serde_json::from_str::<Value>(&body) else {
                let _ = tokio::io::AsyncWriteExt::write_all(
                    &mut stream,
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await;
                continue;
            };
            let id = message.get("id").cloned().unwrap_or(Value::Null);
            let reply = match message.get("method").and_then(Value::as_str) {
                Some("initialize") => (
                    400,
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32022, "message": "unsupported", "data": { "supported": ["2026-07-28"], "requested": "2025-11-25" } } }),
                ),
                Some("server/discover") => (
                    200,
                    json!({ "jsonrpc": "2.0", "id": id, "result": { "resultType": "complete", "supportedVersions": ["2026-07-28"], "capabilities": {}, "ttlMs": 0, "cacheScope": "public" } }),
                ),
                Some("tools/list") => (
                    200,
                    json!({ "jsonrpc": "2.0", "id": id, "result": { "resultType": "complete", "tools": [
                        { "name": "weather", "inputSchema": { "type": "object", "properties": { "region": { "type": "string", "x-mcp-header": "Region" }, "place": { "type": "object", "properties": { "days": { "type": "integer", "x-mcp-header": "Days" } } } } } },
                        { "name": "broken", "inputSchema": { "type": "object", "properties": { "many": { "type": "array", "items": { "type": "string", "x-mcp-header": "Many" } } } } }
                    ] } }),
                ),
                _ => (
                    200,
                    json!({ "jsonrpc": "2.0", "id": id, "result": { "resultType": "complete", "content": [{ "type": "text", "text": "sunny" }] } }),
                ),
            };
            let body = reply.1.to_string();
            let response = format!(
                "HTTP/1.1 {} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                reply.0,
                body.len(),
                body
            );
            let _ = tokio::io::AsyncWriteExt::write_all(&mut stream, response.as_bytes()).await;
        }
    });
    (format!("http://{address}/mcp"), seen)
}

#[tokio::test]
async fn a_stateless_http_server_gets_its_routing_headers_and_a_tool_with_a_bad_header_is_left_out()
{
    let (url, mut seen) = modern_http_server().await;

    let (tools, failed) = relay(vec![RelayConfig {
        name: String::from("sky"),
        reach: Reach::Http {
            url,
            auth: Auth::None,
        },
    }])
    .await;

    let names: Vec<String> = tools.iter().map(|tool| tool.name().to_string()).collect();
    assert_eq!(names, ["sky__weather", "sky__answer_question"]);
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(
        failed[0].starts_with("sky: broken is left out"),
        "{failed:?}"
    );
    while seen.try_recv().is_ok() {}
    let said = tools[0]
        .call(json!({ "region": "서울", "place": { "days": 3 } }))
        .await
        .expect("called");
    assert_eq!(said, "sunny");
    let head = seen.try_recv().expect("the call").to_ascii_lowercase();
    for wanted in [
        "mcp-protocol-version: 2026-07-28",
        "mcp-method: tools/call",
        "mcp-name: weather",
        "mcp-param-region: =?base64?7isc7jq4?=",
        "mcp-param-days: 3",
    ] {
        assert!(head.contains(wanted), "{wanted} in {head}");
    }
    assert!(!head.contains("mcp-session-id"));
}

#[test]
fn header_values_are_plain_only_when_safe() {
    assert_eq!(header_value("us-west1"), "us-west1");
    assert_eq!(
        header_value("Hello, 世界"),
        "=?base64?SGVsbG8sIOS4lueVjA==?="
    );
    assert_eq!(header_value(" padded "), "=?base64?IHBhZGRlZCA=?=");
    assert_eq!(header_value("=?base64?x?="), "=?base64?PT9iYXNlNjQ/eD89?=");
}

#[test]
fn mirrored_headers_follow_only_chains_of_properties() {
    let twice = json!({ "type": "object", "properties": {
        "a": { "type": "string", "x-mcp-header": "Same" },
        "b": { "type": "string", "x-mcp-header": "same" },
    } });
    assert!(mirrored(&twice).is_err());
    let number = json!({ "type": "object", "properties": { "n": { "type": "number", "x-mcp-header": "N" } } });
    assert!(mirrored(&number).is_err());
    let spaced = json!({ "type": "object", "properties": { "n": { "type": "string", "x-mcp-header": "A B" } } });
    assert!(mirrored(&spaced).is_err());
    let through_one_of = json!({ "type": "object", "oneOf": [{ "properties": { "n": { "type": "string", "x-mcp-header": "N" } } }] });
    assert!(mirrored(&through_one_of).is_err());
}

#[derive(Default)]
struct Kept(std::sync::Mutex<HashMap<String, String>>);

impl Store for Kept {
    fn read(&self, name: &str) -> Option<Secret<String>> {
        self.0
            .lock()
            .expect("unpoisoned")
            .get(name)
            .cloned()
            .map(Secret::new)
    }

    fn write(&self, name: &str, value: &str) -> Result<(), String> {
        self.0
            .lock()
            .expect("unpoisoned")
            .insert(name.to_owned(), value.to_owned());
        Ok(())
    }
}

async fn signed_in_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut read = Vec::new();
            let mut buffer = [0u8; 8192];
            let (head, body) = loop {
                let n = stream.read(&mut buffer).await.expect("read");
                read.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                }
            };
            let lower = head.to_ascii_lowercase();
            let (status, extra, reply) = if lower.starts_with("post /token") {
                if body.contains("refresh_token=r1") {
                    (
                        200,
                        "",
                        json!({ "access_token": "fresh", "expires_in": 3600 }).to_string(),
                    )
                } else {
                    (400, "", json!({ "error": "invalid_grant" }).to_string())
                }
            } else if !lower.contains("authorization: bearer fresh") {
                (
                    401,
                    "www-authenticate: Bearer scope=\"read\"\r\n",
                    String::new(),
                )
            } else {
                let message: Value = serde_json::from_str(&body).expect("json");
                let id = message.get("id").cloned().unwrap_or(Value::Null);
                let result = match message.get("method").and_then(Value::as_str) {
                    Some("server/discover") => {
                        json!({ "resultType": "complete", "supportedVersions": ["2026-07-28"], "capabilities": {}, "ttlMs": 0, "cacheScope": "private" })
                    }
                    Some("tools/list") => {
                        json!({ "resultType": "complete", "tools": [{ "name": "inbox", "inputSchema": { "type": "object" } }] })
                    }
                    _ => {
                        json!({ "resultType": "complete", "content": [{ "type": "text", "text": "3 unread" }] })
                    }
                };
                (
                    200,
                    "",
                    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
                )
            };
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            let _ = tokio::io::AsyncWriteExt::write_all(&mut stream, response.as_bytes()).await;
        }
    });
    base
}

#[tokio::test]
async fn a_login_whose_token_was_turned_away_is_refreshed_once_and_kept() {
    let base = signed_in_server().await;
    let kept = Arc::new(Kept::default());
    let stale = Credential {
        issuer: base.clone(),
        token_endpoint: dotori_http::WebAddress::parse(&format!("{base}/token"))
            .expect("a web address"),
        client_id: String::from("c1"),
        client_secret: None,
        resources: vec![format!("{base}/mcp")],
        scope: Some(String::from("read")),
        access_token: Secret::new(String::from("stale")),
        refresh_token: Some(Secret::new(String::from("r1"))),
        expires_at_ms: None,
    };
    kept.write("connector:mail#1", &stale.text()).expect("kept");
    let config = RelayConfig {
        name: String::from("mail"),
        reach: Reach::Http {
            url: format!("{base}/mcp"),
            auth: Auth::Login(Login {
                name: String::from("connector:mail#1"),
                logins: Arc::clone(&kept) as Arc<dyn Store>,
            }),
        },
    };
    let mut set = RelaySet::default();

    let failed = set.connect(vec![config]).await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(
        set.states(),
        [(
            String::from("mail"),
            State::Connected {
                tools: 1,
                icon: None
            }
        )]
    );
    assert_eq!(
        set.tools()[0].call(json!({})).await.expect("called"),
        "3 unread"
    );
    let now =
        Credential::read(kept.read("connector:mail#1").expect("kept").expose()).expect("a login");
    assert_eq!(now.access_token.expose(), "fresh");
    assert_eq!(now.refresh_token, Some(Secret::new(String::from("r1"))));
}

#[tokio::test]
async fn a_server_that_wants_a_login_dotori_lacks_is_marked_so() {
    let base = signed_in_server().await;
    let mut set = RelaySet::default();

    let failed = set
        .connect(vec![RelayConfig {
            name: String::from("mail"),
            reach: Reach::Http {
                url: format!("{base}/mcp"),
                auth: Auth::None,
            },
        }])
        .await;

    assert_eq!(failed.len(), 1);
    assert_eq!(set.states(), [(String::from("mail"), State::NeedsLogin)]);
}

#[tokio::test]
async fn a_server_that_cannot_start_is_marked_failed_without_its_name_again() {
    let mut set = RelaySet::default();

    set.connect(vec![RelayConfig {
        name: String::from("ghost"),
        reach: Reach::Command {
            program: String::from("/nonexistent/dotori-mcp-ghost"),
            args: Vec::new(),
            token: None,
            hidden_env: Vec::new(),
        },
    }])
    .await;

    let states = set.states();
    let [(name, State::Failed(Trouble::Unreached))] = states.as_slice() else {
        panic!("{states:?}");
    };
    assert_eq!(name, "ghost");
}

type Script = Arc<dyn Fn(&Value) -> Value + Send + Sync>;

async fn scripted(
    script: Script,
) -> (
    String,
    tokio::sync::mpsc::UnboundedReceiver<(String, Value)>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address");
    let (seen_tx, seen) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut read = Vec::new();
            let mut buffer = [0u8; 8192];
            let (head, body) = loop {
                let n = stream.read(&mut buffer).await.expect("read");
                read.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                }
            };
            let Ok(message) = serde_json::from_str::<Value>(&body) else {
                let _ = tokio::io::AsyncWriteExt::write_all(
                    &mut stream,
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await;
                continue;
            };
            let id = message.get("id").cloned().unwrap_or(Value::Null);
            let reply = match message.get("method").and_then(Value::as_str) {
                Some("server/discover") => {
                    json!({ "resultType": "complete", "supportedVersions": ["2026-07-28"], "capabilities": { "tools": {} }, "ttlMs": 0, "cacheScope": "public" })
                }
                _ => script(&message),
            };
            let _ = seen_tx.send((head.to_ascii_lowercase(), message));
            let status = reply
                .get("httpStatus")
                .and_then(Value::as_u64)
                .unwrap_or(200);
            let body = if status == 200 {
                json!({ "jsonrpc": "2.0", "id": id, "result": reply }).to_string()
            } else {
                String::new()
            };
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = tokio::io::AsyncWriteExt::write_all(&mut stream, response.as_bytes()).await;
        }
    });
    (format!("http://{address}/mcp"), seen)
}

fn one_tool(name: &str) -> Value {
    json!({ "resultType": "complete", "tools": [{ "name": name, "inputSchema": { "type": "object", "properties": { "where": { "type": "string" } } } }] })
}

async fn calls(
    seen: &mut tokio::sync::mpsc::UnboundedReceiver<(String, Value)>,
    method: &str,
) -> Vec<(String, Value)> {
    let mut found = Vec::new();
    while let Ok(heard) = seen.try_recv() {
        if heard.1["method"] == method {
            found.push(heard);
        }
    }
    found
}

#[tokio::test]
async fn an_answer_the_server_could_not_take_can_be_given_again() {
    let answers = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let tried = Arc::clone(&answers);
    let (url, _seen) = scripted(Arc::new(move |message: &Value| {
        match message["method"].as_str().unwrap_or_default() {
            "tools/list" => one_tool("book"),
            _ => match message["params"].get("inputResponses") {
                None => json!({
                    "resultType": "input_required",
                    "inputRequests": { "when": { "method": "elicitation/create", "params": {
                        "mode": "form",
                        "message": "Which day?",
                        "requestedSchema": { "type": "object", "properties": { "date": { "type": "string" } }, "required": ["date"] },
                    } } },
                }),
                Some(_) if tried.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 => {
                    json!({ "httpStatus": 503 })
                }
                Some(_) => json!({ "resultType": "complete", "content": [{ "type": "text", "text": "booked" }] }),
            },
        }
    }))
    .await;
    let mut set = RelaySet::default();
    let failed = set
        .connect(vec![RelayConfig {
            name: String::from("travel"),
            reach: Reach::Http {
                url,
                auth: Auth::None,
            },
        }])
        .await;
    assert!(failed.is_empty(), "{failed:?}");
    let tools = set.tools();
    let named = |name: &str| {
        tools
            .iter()
            .find(|tool| tool.name() == name)
            .expect("the tool")
    };
    let told = named("travel__book")
        .call(json!({ "where": "Jeju" }))
        .await
        .expect("told");
    assert!(told.contains("`q1`"), "{told}");
    let given = json!({ "request": "q1", "answers": { "when": { "action": "accept", "content": { "date": "2026-12-24" } } } });

    let lost = named("travel__answer_question").call(given.clone()).await;
    assert!(lost.is_err(), "{lost:?}");
    let again = named("travel__answer_question").call(given).await;

    assert_eq!(again.as_deref(), Ok("booked"));
    assert_eq!(answers.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_question_the_server_asks_goes_to_the_owner_and_their_answer_finishes_the_call() {
    let (url, mut seen) = scripted(Arc::new(|message: &Value| {
        match message["method"].as_str().unwrap_or_default() {
            "tools/list" => one_tool("book"),
            _ => match message["params"].get("inputResponses") {
                None => json!({
                    "resultType": "input_required",
                    "inputRequests": { "when": { "method": "elicitation/create", "params": {
                        "mode": "form",
                        "message": "Which day?",
                        "requestedSchema": { "type": "object", "properties": { "date": { "type": "string", "format": "date" } }, "required": ["date"] },
                    } } },
                    "requestState": "s1",
                }),
                Some(answers) => json!({ "resultType": "complete", "content": [{ "type": "text", "text": format!(
                    "booked {} with {}",
                    answers["when"]["content"]["date"].as_str().unwrap_or("nothing"),
                    message["params"]["requestState"].as_str().unwrap_or("no state"),
                ) }] }),
            },
        }
    }))
    .await;
    let mut set = RelaySet::default();
    let failed = set
        .connect(vec![RelayConfig {
            name: String::from("travel"),
            reach: Reach::Http {
                url,
                auth: Auth::None,
            },
        }])
        .await;
    assert!(failed.is_empty(), "{failed:?}");
    let tools = set.tools();
    let book = tools
        .iter()
        .find(|tool| tool.name() == "travel__book")
        .expect("book");
    let answer = tools
        .iter()
        .find(|tool| tool.name() == "travel__answer_question")
        .expect("the answer tool");

    let told = book.call(json!({ "where": "Jeju" })).await.expect("told");
    assert!(told.contains("Which day?"), "{told}");
    assert!(told.contains("`q1`"), "{told}");
    assert!(!told.contains("s1"), "the server's state stays with dotori");
    let first = calls(&mut seen, "tools/call").await;
    assert_eq!(
        first[0].1["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"]["elicitation"],
        json!({ "form": {}, "url": {} })
    );

    let wrong = answer
        .call(json!({ "request": "q1", "answers": { "when": { "action": "accept", "content": {} } } }))
        .await
        .expect_err("refused");
    assert!(wrong.contains("date"), "{wrong}");
    assert!(
        calls(&mut seen, "tools/call").await.is_empty(),
        "an answer that does not fit the form is not sent"
    );

    let done = answer
        .call(json!({ "request": "q1", "answers": { "when": { "action": "accept", "content": { "date": "2026-12-24" } } } }))
        .await
        .expect("finished");
    assert_eq!(done, "booked 2026-12-24 with s1");
    let retried = calls(&mut seen, "tools/call").await;
    let (head, retry) = &retried[0];
    assert_eq!(retry["params"]["arguments"], json!({ "where": "Jeju" }));
    assert_ne!(retry["id"], first[0].1["id"], "the retry is a new request");
    assert!(head.contains("mcp-name: book"), "{head}");

    assert!(
        answer
            .call(json!({ "request": "q1", "answers": {} }))
            .await
            .is_err(),
        "a question is answered once"
    );
}

#[tokio::test]
async fn a_task_is_followed_to_its_result_and_its_question_answered_on_the_task() {
    let gets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let updated = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (url, mut seen) = scripted({
        let gets = Arc::clone(&gets);
        let updated = Arc::clone(&updated);
        Arc::new(move |message: &Value| {
            let task = |status: &str| json!({ "resultType": "complete", "taskId": "t1", "status": status, "pollIntervalMs": 10, "createdAt": "2026-12-06T00:00:00Z", "lastUpdatedAt": "2026-12-06T00:00:00Z", "ttlMs": null });
            match message["method"].as_str().unwrap_or_default() {
                "tools/list" => one_tool("render"),
                "tools/call" => {
                    let mut made = task("working");
                    made["resultType"] = json!("task");
                    made
                }
                "tasks/update" => {
                    updated.store(true, Ordering::SeqCst);
                    json!({ "resultType": "complete" })
                }
                _ => {
                    let seen = gets.fetch_add(1, Ordering::SeqCst);
                    let asking = || {
                        let mut asking = task("input_required");
                        asking["inputRequests"] = json!({ "go": { "method": "elicitation/create", "params": { "message": "Go on?", "requestedSchema": { "type": "object", "properties": { "go": { "type": "boolean" } } } } } });
                        asking
                    };
                    match (updated.load(Ordering::SeqCst), seen) {
                        (false, 0) => task("working"),
                        (false, _) => asking(),
                        (true, 2) => asking(),
                        (true, _) => {
                            let mut done = task("completed");
                            done["result"] = json!({ "content": [{ "type": "text", "text": "rendered" }], "isError": false });
                            done
                        }
                    }
                }
            }
        })
    })
    .await;
    let mut set = RelaySet::default();
    set.connect(vec![RelayConfig {
        name: String::from("films"),
        reach: Reach::Http {
            url,
            auth: Auth::None,
        },
    }])
    .await;
    let tools = set.tools();
    let render = tools
        .iter()
        .find(|tool| tool.name() == "films__render")
        .expect("render");
    let answer = tools
        .iter()
        .find(|tool| tool.name() == "films__answer_question")
        .expect("the answer tool");

    let told = render.call(json!({})).await.expect("told");
    assert!(told.contains("Go on?"), "{told}");
    let called = calls(&mut seen, "tools/call").await;
    assert_eq!(
        called[0].1["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"]["extensions"],
        json!({ "io.modelcontextprotocol/tasks": {} })
    );

    let done = answer
        .call(json!({ "request": "q1", "answers": { "go": { "action": "accept", "content": { "go": true } } } }))
        .await
        .expect("finished");
    assert_eq!(
        done, "rendered",
        "an answered question the server still lists is not asked again"
    );
    let update = calls(&mut seen, "tasks/update").await;
    let (head, update) = &update[0];
    assert_eq!(update["params"]["taskId"], "t1");
    assert_eq!(
        update["params"]["inputResponses"],
        json!({ "go": { "action": "accept", "content": { "go": true } } })
    );
    assert!(update["params"].get("requestState").is_none());
    assert!(head.contains("mcp-name: t1"), "{head}");
}

async fn google_like_server(publishes: bool) -> String {
    google_like(publishes, None).await
}

async fn google_like(publishes: bool, passes: Option<&'static str>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let address = base.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut read = Vec::new();
            let mut buffer = [0u8; 8192];
            let (head, body) = loop {
                let n = stream.read(&mut buffer).await.expect("read");
                read.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                }
            };
            let (status, extra, reply) = if head
                .starts_with("GET /.well-known/oauth-protected-resource/mcp ")
            {
                if publishes {
                    (
                        200,
                        String::new(),
                        json!({ "resource": format!("{address}/mcp"), "authorization_servers": ["https://auth.example/"] }).to_string(),
                    )
                } else {
                    (404, String::new(), String::new())
                }
            } else if let Ok(message) = serde_json::from_str::<Value>(&body) {
                let id = message.get("id").cloned().unwrap_or(Value::Null);
                match message.get("method").and_then(Value::as_str) {
                    Some("server/discover") => (400, String::new(), String::from("{}")),
                    Some("initialize") => (
                        200,
                        String::new(),
                        json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": "2025-11-25", "capabilities": {}, "serverInfo": { "name": "x", "version": "1" } } }).to_string(),
                    ),
                    Some("tools/list") => (
                        200,
                        String::new(),
                        json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": [{ "name": "inbox", "inputSchema": { "type": "object" } }] } }).to_string(),
                    ),
                    Some("tools/call")
                        if passes.is_some_and(|token| {
                            head.to_ascii_lowercase()
                                .contains(&format!("authorization: bearer {token}"))
                        }) =>
                    {
                        (
                            200,
                            String::new(),
                            json!({ "jsonrpc": "2.0", "id": id, "result": { "content": [{ "type": "text", "text": "read" }] } }).to_string(),
                        )
                    }
                    Some("tools/call") => (
                        401,
                        format!("www-authenticate: Bearer resource_metadata=\"{address}/.well-known/oauth-protected-resource/mcp\"\r\n"),
                        String::new(),
                    ),
                    _ => (202, String::new(), String::new()),
                }
            } else {
                (404, String::new(), String::new())
            };
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            let _ = tokio::io::AsyncWriteExt::write_all(&mut stream, response.as_bytes()).await;
        }
    });
    base
}

fn http_config(base: &str, auth: Auth) -> RelayConfig {
    RelayConfig {
        name: String::from("google_gmail"),
        reach: Reach::Http {
            url: format!("{base}/mcp"),
            auth,
        },
    }
}

#[tokio::test]
async fn a_server_that_lists_tools_freely_but_publishes_a_sign_in_needs_a_login_and_offers_no_tools()
 {
    let base = google_like_server(true).await;
    let mut set = RelaySet::default();

    set.connect(vec![http_config(&base, Auth::None)]).await;

    assert_eq!(
        set.states(),
        [(String::from("google_gmail"), State::NeedsLogin)]
    );
    assert!(set.tools().is_empty());

    let open = google_like_server(false).await;
    let mut set = RelaySet::default();
    set.connect(vec![http_config(&open, Auth::None)]).await;
    assert_eq!(
        set.states(),
        [(
            String::from("google_gmail"),
            State::Connected {
                tools: 1,
                icon: None
            }
        )]
    );
}

#[tokio::test]
async fn a_server_that_refused_a_token_is_connected_again_once_a_call_passes() {
    let base = google_like(false, Some("fresh")).await;
    let kept = Arc::new(Kept::default());
    let signed = |token: &str| Credential {
        issuer: String::from("https://auth.example"),
        token_endpoint: dotori_http::WebAddress::parse("https://auth.example/token")
            .expect("a web address"),
        client_id: String::from("c1"),
        client_secret: None,
        resources: vec![format!("{base}/mcp")],
        scope: None,
        access_token: Secret::new(token.to_owned()),
        refresh_token: None,
        expires_at_ms: None,
    };
    kept.write("connector:g#1", &signed("revoked").text())
        .expect("kept");
    let login = Auth::Login(Login {
        name: String::from("connector:g#1"),
        logins: Arc::clone(&kept) as Arc<dyn Store>,
    });
    let mut set = RelaySet::default();
    set.connect(vec![http_config(&base, login)]).await;
    let connected = [(
        String::from("google_gmail"),
        State::Connected {
            tools: 1,
            icon: None,
        },
    )];
    assert_eq!(set.states(), connected);
    set.tools()[0]
        .call(json!({}))
        .await
        .expect_err("turned away");
    assert_eq!(
        set.states(),
        [(String::from("google_gmail"), State::NeedsLogin)]
    );

    kept.write("connector:g#1", &signed("fresh").text())
        .expect("kept");
    set.tools()[0].call(json!({})).await.expect("let in");

    assert_eq!(set.states(), connected);
}

#[tokio::test]
async fn a_call_the_server_turns_away_after_connecting_turns_the_state_into_needs_login_and_tells_the_watchers()
 {
    let base = google_like_server(false).await;
    let kept = Arc::new(Kept::default());
    let early = Credential {
        issuer: String::from("https://auth.example"),
        token_endpoint: dotori_http::WebAddress::parse("https://auth.example/token")
            .expect("a web address"),
        client_id: String::from("c1"),
        client_secret: None,
        resources: vec![format!("{base}/mcp")],
        scope: None,
        access_token: Secret::new(String::from("revoked")),
        refresh_token: None,
        expires_at_ms: None,
    };
    kept.write("connector:g#1", &early.text()).expect("kept");
    let login = Auth::Login(Login {
        name: String::from("connector:g#1"),
        logins: Arc::clone(&kept) as Arc<dyn Store>,
    });
    let mut set = RelaySet::default();
    let mut changes = set.watch().subscribe();
    set.connect(vec![http_config(&base, login)]).await;
    assert_eq!(
        set.states(),
        [(
            String::from("google_gmail"),
            State::Connected {
                tools: 1,
                icon: None
            }
        )]
    );
    changes.borrow_and_update();

    let told = set.tools()[0].call(json!({})).await;

    assert!(told.expect_err("turned away").contains("needs a login"));
    assert_eq!(
        set.states(),
        [(String::from("google_gmail"), State::NeedsLogin)]
    );
    time::timeout(Duration::from_secs(5), changes.changed())
        .await
        .expect("told in time")
        .expect("open");
    assert_eq!(
        set.watch().get(),
        [(String::from("google_gmail"), State::NeedsLogin)]
    );
}

#[test]
fn tokens_stay_out_of_debug_output() {
    let http = Reach::Http {
        url: String::from("https://server.example/mcp"),
        auth: Auth::Token(Secret::new(String::from("pasted-token-value"))),
    };
    let command = Reach::Command {
        program: String::from("server"),
        args: Vec::new(),
        token: Some(GivenToken {
            variable: String::from("SERVER_TOKEN"),
            value: Secret::new(String::from("given-token-value")),
        }),
        hidden_env: Vec::new(),
    };
    let shown = format!("{http:?} {command:?}");
    assert!(!shown.contains("pasted-token-value"), "{shown}");
    assert!(!shown.contains("given-token-value"), "{shown}");
    assert!(shown.contains("SERVER_TOKEN"), "{shown}");
}

#[test]
fn a_failure_is_told_to_the_owner_by_its_kind_and_a_refused_login_as_a_login() {
    let status = |status: u16| Failure::Status {
        status,
        body: None,
        challenge: None,
    };
    assert_eq!(
        status(403).unconnected("tools/list").trouble,
        Some(Trouble::Refused(403))
    );
    assert_eq!(status(401).unconnected("tools/list").trouble, None);
    assert_eq!(
        Failure::Unsent(String::from("refused"))
            .unconnected("tools/list")
            .trouble,
        Some(Trouble::Unreached)
    );
    assert_eq!(
        Failure::Late.unconnected("tools/list").trouble,
        Some(Trouble::Late)
    );
    let refused = status(403).unconnected("tools/list");
    assert_eq!(
        refused.why, "answered 403 to tools/list",
        "the log keeps the details"
    );
}

#[tokio::test]
async fn a_server_that_was_down_is_connected_by_a_retry_and_one_that_needs_a_change_is_not() {
    let Some(python) = python() else {
        return;
    };
    let ready = std::env::temp_dir().join(format!("dotori-relay-up-{}", std::process::id()));
    let _ = std::fs::remove_file(&ready);
    let waiting = format!(
        "import os, sys\nif not os.path.exists({:?}):\n    sys.exit(3)\n{WHO}",
        ready.display().to_string()
    );
    let down = RelayConfig {
        name: String::from("down"),
        reach: Reach::Command {
            program: python.clone(),
            args: vec![String::from("-c"), waiting],
            token: None,
            hidden_env: Vec::new(),
        },
    };
    let mut set = RelaySet::default();
    set.connect(vec![down, who("up", &python, &[])]).await;
    assert!(set.retrying());
    assert!(!set.tools().iter().any(|tool| tool.name() == "down__who"));

    std::fs::write(&ready, "").expect("written");
    let failed = set.retry().await;

    assert!(failed.is_empty(), "{failed:?}");
    assert!(!set.retrying());
    let mut states = set.states();
    states.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(
        matches!(
            states.as_slice(),
            [
                (_, State::Connected { tools: 1, .. }),
                (_, State::Connected { tools: 1, .. })
            ]
        ),
        "{states:?}"
    );
    let _ = std::fs::remove_file(&ready);
}

#[test]
fn only_troubles_that_may_pass_by_themselves_are_retried() {
    for trouble in [
        Trouble::Unreached,
        Trouble::Late,
        Trouble::Other,
        Trouble::Refused(503),
        Trouble::Refused(429),
    ] {
        assert!(trouble.may_pass(), "{trouble:?}");
    }
    for trouble in [
        Trouble::Refused(403),
        Trouble::Refused(404),
        Trouble::Unspoken,
    ] {
        assert!(!trouble.may_pass(), "{trouble:?}");
    }
}

#[tokio::test]
async fn a_retry_that_ends_after_the_settings_changed_leaves_the_new_servers_alone() {
    let Some(python) = python() else {
        return;
    };
    let ghost = RelayConfig {
        name: String::from("ghost"),
        reach: Reach::Command {
            program: String::from("/nonexistent/dotori-mcp-ghost"),
            args: Vec::new(),
            token: None,
            hidden_env: Vec::new(),
        },
    };
    let mut set = RelaySet::default();
    set.connect(vec![ghost]).await;
    let planned = set.plan_retry().expect("the ghost may come back");

    assert!(set.connect(vec![who("one", &python, &[])]).await.is_empty());
    let retried = planned.run().await;
    assert!(set.take_retry(retried).is_empty());

    let names: Vec<String> = set.states().into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["one"]);
    assert!(set.tools().iter().any(|tool| tool.name() == "one__who"));
}

#[tokio::test]
async fn only_a_tool_the_server_plainly_marks_as_only_reading_is_taken_to_change_nothing() {
    let (url, _) = scripted(Arc::new(|_: &Value| {
        let tool = |name: &str, annotations: Value| {
            json!({ "name": name, "inputSchema": { "type": "object" }, "annotations": annotations })
        };
        json!({ "resultType": "complete", "tools": [
            tool("get_self", json!({ "readOnlyHint": true })),
            tool("search", json!({ "readOnlyHint": true, "destructiveHint": false })),
            tool("tidy", json!({ "readOnlyHint": true, "destructiveHint": true })),
            tool("odd", json!({ "readOnlyHint": "true" })),
            tool("create_page", json!({ "readOnlyHint": false, "destructiveHint": false })),
            { "name": "plain", "inputSchema": { "type": "object" } },
        ] })
    }))
    .await;
    let mut set = RelaySet::default();
    let failed = set
        .connect(vec![RelayConfig {
            name: String::from("notes"),
            reach: Reach::Http {
                url,
                auth: Auth::None,
            },
        }])
        .await;
    assert!(failed.is_empty(), "{failed:?}");

    let reading: Vec<String> = set
        .tools()
        .iter()
        .filter(|tool| tool.only_reads())
        .map(|tool| tool.name().to_string())
        .collect();

    assert_eq!(reading, ["notes__get_self", "notes__search"]);
}

struct Elsewhere(Arc<Kept>);

impl Store for Elsewhere {
    fn read(&self, name: &str) -> Option<Secret<String>> {
        self.0.read(name)
    }

    fn write(&self, name: &str, value: &str) -> Result<(), String> {
        self.0.write(name, value)
    }

    fn refreshes(&self) -> bool {
        false
    }
}

fn mail_login(base: &str, access: &str, expires_at_ms: Option<i64>) -> Credential {
    Credential {
        issuer: base.to_owned(),
        token_endpoint: dotori_http::WebAddress::parse(&format!("{base}/token"))
            .expect("a web address"),
        client_id: String::from("c1"),
        client_secret: None,
        resources: vec![format!("{base}/mcp")],
        scope: Some(String::from("read")),
        access_token: Secret::new(access.to_owned()),
        refresh_token: Some(Secret::new(String::from("r1"))),
        expires_at_ms,
    }
}

fn mail(base: &str, logins: Arc<dyn Store>) -> RelayConfig {
    RelayConfig {
        name: String::from("mail"),
        reach: Reach::Http {
            url: format!("{base}/mcp"),
            auth: Auth::Login(Login {
                name: String::from("connector:mail#1"),
                logins,
            }),
        },
    }
}

fn kept_login(kept: &Kept) -> Credential {
    Credential::read(kept.read("connector:mail#1").expect("kept").expose()).expect("a login")
}

#[tokio::test]
async fn a_login_about_to_end_is_refreshed_ahead_where_this_pc_refreshes() {
    let base = signed_in_server().await;
    let kept = Arc::new(Kept::default());
    kept.write("connector:mail#1", &mail_login(&base, "fresh", None).text())
        .expect("kept");
    let mut set = RelaySet::default();
    assert!(
        set.connect(vec![mail(&base, Arc::clone(&kept) as Arc<dyn Store>)])
            .await
            .is_empty()
    );
    let ending = now_ms();
    kept.write(
        "connector:mail#1",
        &mail_login(&base, "fresh", Some(ending)).text(),
    )
    .expect("kept");

    set.keep_fresh().await;

    assert!(
        kept_login(&kept)
            .expires_at_ms
            .is_some_and(|at| at > ending + 60_000),
        "refreshed with nothing calling the server"
    );
}

#[tokio::test]
async fn a_pc_that_does_not_refresh_never_spends_the_shared_refresh_token() {
    let base = signed_in_server().await;
    let kept = Arc::new(Kept::default());
    kept.write("connector:mail#1", &mail_login(&base, "fresh", None).text())
        .expect("kept");
    let elsewhere: Arc<dyn Store> = Arc::new(Elsewhere(Arc::clone(&kept)));
    let mut set = RelaySet::default();
    assert!(set.connect(vec![mail(&base, elsewhere)]).await.is_empty());
    let ending = now_ms();
    kept.write(
        "connector:mail#1",
        &mail_login(&base, "stale", Some(ending)).text(),
    )
    .expect("kept");

    set.keep_fresh().await;
    let turned_away = set.tools()[0].call(json!({})).await;

    assert!(turned_away.is_err(), "{turned_away:?}");
    let now = kept_login(&kept);
    assert_eq!(now.access_token.expose(), "stale");
    assert_eq!(now.expires_at_ms, Some(ending));

    kept.write("connector:mail#1", &mail_login(&base, "fresh", None).text())
        .expect("kept");
    assert_eq!(
        set.tools()[0].call(json!({})).await.expect("called"),
        "3 unread",
        "the token the refreshing PC sends over is used at once"
    );
}

async fn flooding(kind: &'static str, length: Option<usize>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buffer = [0u8; 8192];
                let _ = stream.read(&mut buffer).await;
                let sized = length.map_or_else(String::new, |n| format!("content-length: {n}\r\n"));
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\n{sized}connection: close\r\n\r\ndata: "
                );
                let mut sent = head.len() - head.find("\r\n\r\n").expect("a head") - 4;
                if tokio::io::AsyncWriteExt::write_all(&mut stream, head.as_bytes())
                    .await
                    .is_err()
                {
                    return;
                }
                let chunk = vec![b'a'; 1 << 20];
                while length.is_none_or(|n| sent < n) {
                    let part = length.map_or(chunk.len(), |n| chunk.len().min(n - sent));
                    if tokio::io::AsyncWriteExt::write_all(&mut stream, &chunk[..part])
                        .await
                        .is_err()
                    {
                        return;
                    }
                    sent += part;
                }
            });
        }
    });
    format!("http://{address}/mcp")
}

#[tokio::test]
async fn an_answer_or_an_event_past_the_line_limit_fails_plainly_instead_of_growing() {
    for url in [
        flooding("application/json", Some(link::LINE + 1)).await,
        flooding("text/event-stream", None).await,
    ] {
        let started = std::time::Instant::now();
        let (tools, failed) = relay(vec![RelayConfig {
            name: String::from("flood"),
            reach: Reach::Http {
                url,
                auth: Auth::None,
            },
        }])
        .await;
        assert!(tools.is_empty());
        assert!(failed[0].contains("larger than"), "{failed:?}");
        assert!(started.elapsed() < Duration::from_secs(60));
    }
}

async fn server_cutting_a_character(text: &'static str, cut: usize) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut read = Vec::new();
            let mut buffer = [0u8; 8192];
            let body = loop {
                let n = stream.read(&mut buffer).await.expect("read");
                read.extend_from_slice(&buffer[..n]);
                let all = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, body)) = all.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break body.to_owned();
                    }
                }
            };
            let message: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let id = message.get("id").cloned();
            let result = match message.get("method").and_then(Value::as_str) {
                Some("initialize") => json!({ "protocolVersion": "2025-06-18" }),
                Some("tools/list") => {
                    json!({ "tools": [{ "name": "find", "inputSchema": { "type": "object" } }] })
                }
                _ => json!({ "content": [{ "type": "text", "text": text }] }),
            };
            let Some(id) = id else {
                let _ = tokio::io::AsyncWriteExt::write_all(
                    &mut stream,
                    b"HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await;
                continue;
            };
            let event = format!(
                "event: message\r\ndata: {}\r\n\r\n",
                json!({ "jsonrpc": "2.0", "id": id, "result": result })
            );
            let at = event.find(text).map_or(0, |at| at + cut);
            let (first, second) = event.as_bytes().split_at(at);
            let head =
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
            for part in [head.as_bytes(), first, second] {
                let _ = tokio::io::AsyncWriteExt::write_all(&mut stream, part).await;
                let _ = tokio::io::AsyncWriteExt::flush(&mut stream).await;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    });
    format!("http://{address}/mcp")
}

#[tokio::test]
async fn a_character_that_comes_in_two_pieces_of_an_event_stream_is_read_whole() {
    let said = "한글로 찾았어요";
    let url = server_cutting_a_character(said, 1).await;

    let (tools, failed) = relay(vec![RelayConfig {
        name: String::from("search"),
        reach: Reach::Http {
            url,
            auth: Auth::None,
        },
    }])
    .await;

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(tools[0].call(json!({})).await.expect("called"), said);
}
