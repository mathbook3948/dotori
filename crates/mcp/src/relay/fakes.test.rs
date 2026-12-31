use std::io::BufRead;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

use super::super::Reach;
use super::super::RelayConfig;

pub(super) const PROCESS: &str = "process";
pub(super) const HELD: &str = "held";
pub(super) const GO_ON: &str = "go-on";
const LAST_OWN_ARGUMENT: &str = "--nocapture";

pub(super) enum Fake<'a> {
    Mail,
    Env,
    Who,
    WhoAlone(&'a Path),
    WhoOnceThere(&'a Path),
    WhoStartsSlowly(&'a Path),
    Beats(&'a Path),
    BeatsWrapped(&'a Path),
    Modern,
    ModernAnswersLate,
    PingsFirst,
    PingsFirstAnswersLate,
    SilentOnDiscover,
}

impl Fake<'_> {
    fn arguments(&self) -> Vec<String> {
        let (kind, paths) = match self {
            Self::Mail => ("mail", Vec::new()),
            Self::Env => ("env", Vec::new()),
            Self::Who => ("who", Vec::new()),
            Self::WhoAlone(lock) => ("who-alone", vec![lock]),
            Self::WhoOnceThere(there) => ("who-once-there", vec![there]),
            Self::WhoStartsSlowly(folder) => ("who-starts-slowly", vec![folder]),
            Self::Beats(beat) => ("beats", vec![beat]),
            Self::BeatsWrapped(beat) => ("beats-wrapped", vec![beat]),
            Self::Modern => ("modern", Vec::new()),
            Self::ModernAnswersLate => ("modern-answers-late", Vec::new()),
            Self::PingsFirst => ("pings-first", Vec::new()),
            Self::PingsFirstAnswersLate => ("pings-first-answers-late", Vec::new()),
            Self::SilentOnDiscover => ("silent-on-discover", Vec::new()),
        };
        let test = format!(
            "{}::the_fake_server_other_tests_start",
            module_path!().split_once("::").expect("a crate name").1
        );
        [&test, "--exact", "--ignored", LAST_OWN_ARGUMENT, kind]
            .into_iter()
            .map(str::to_owned)
            .chain(
                paths
                    .iter()
                    .map(|path| path.to_str().expect("a path").to_owned()),
            )
            .collect()
    }

    pub(super) fn named(&self, name: &str) -> RelayConfig {
        RelayConfig {
            name: name.to_owned(),
            reach: Reach::Command {
                program: own_program(),
                args: self.arguments(),
                token: None,
                hidden_env: Vec::new(),
            },
        }
    }
}

fn own_program() -> String {
    std::env::current_exe()
        .expect("this test program")
        .to_str()
        .expect("a path")
        .to_owned()
}

#[test]
#[ignore = "the tests beside it start it as the server they relay"]
fn the_fake_server_other_tests_start() {
    let mut given = std::env::args().skip_while(|argument| argument != LAST_OWN_ARGUMENT);
    let Some(kind) = given.nth(1) else {
        return;
    };
    let paths: Vec<PathBuf> = given.map(PathBuf::from).collect();
    println!();
    match kind.as_str() {
        "mail" => mail(),
        "env" => env(),
        "who" => who(),
        "who-alone" => {
            let _held = held_alone(&paths[0]);
            who();
        }
        "who-once-there" => {
            if !paths[0].exists() {
                std::process::exit(3);
            }
            who();
        }
        "who-starts-slowly" => {
            let held = std::fs::File::create(paths[0].join(HELD)).expect("made");
            held.lock().expect("held while it runs");
            let process = format!("{}\n", std::process::id());
            std::fs::write(paths[0].join(PROCESS), process).expect("told");
            while !paths[0].join(GO_ON).exists() {
                std::thread::sleep(Duration::from_millis(10));
            }
            who();
        }
        "beats" => beats(&paths[0]),
        "beats-wrapped" => wraps(&Fake::Beats(&paths[0])),
        "modern" => modern(messages()),
        "modern-answers-late" => modern(after_two(messages())),
        "pings-first" => pings_first(messages()),
        "pings-first-answers-late" => pings_first(after_two(messages())),
        "silent-on-discover" => silent_on_discover(),
        other => panic!("no fake server {other}"),
    }
}

fn messages() -> impl Iterator<Item = Value> {
    std::io::stdin()
        .lock()
        .lines()
        .map_while(Result::ok)
        .map(|line| serde_json::from_str(&line).expect("a message"))
}

fn requests() -> impl Iterator<Item = Value> {
    messages().filter(|message| message.get("id").is_some())
}

fn after_two(mut messages: impl Iterator<Item = Value>) -> impl Iterator<Item = Value> {
    let probe_and_handshake: Vec<Value> = messages.by_ref().take(2).collect();
    probe_and_handshake.into_iter().chain(messages)
}

fn say(message: &Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{message}").expect("written");
    out.flush().expect("sent");
}

fn answer(request: &Value, result: &Value) {
    say(&json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }));
}

fn refuse(request: &Value, code: i64, message: &str) {
    say(&json!({
        "jsonrpc": "2.0",
        "id": request["id"],
        "error": { "code": code, "message": message },
    }));
}

fn agreed(version: &str, name: &str) -> Value {
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": name },
    })
}

fn mail() {
    for request in requests() {
        let params = &request["params"];
        let result = match (request["method"].as_str(), params["name"].as_str()) {
            (Some("initialize"), _) => {
                let mut agreed = agreed("2025-11-25", "fake");
                agreed["serverInfo"]["icons"] = json!([
                    { "src": "https://fake.example/16.png", "sizes": ["16x16"] },
                    { "src": "https://fake.example/128.png", "sizes": ["128x128"] },
                    { "src": "file:///etc/hosts", "sizes": ["any"] },
                ]);
                agreed
            }
            (Some("tools/list"), _) if params.get("cursor").is_none() => json!({
                "tools": [{
                    "name": "echo",
                    "description": "Says it back.",
                    "inputSchema": { "type": "object" },
                }],
                "nextCursor": "2",
            }),
            (Some("tools/list"), _) => json!({ "tools": [
                {
                    "name": "send_mail",
                    "description": "Sends mail.",
                    "inputSchema": { "type": "object" },
                },
                { "name": "bad name!" },
            ] }),
            (Some("tools/call"), Some("quit")) => std::process::exit(0),
            (Some("tools/call"), Some("echo")) => {
                let said = format!("echo {}", params["arguments"]);
                json!({ "content": [{ "type": "text", "text": said }] })
            }
            _ => json!({ "content": [{ "type": "text", "text": "refused" }], "isError": true }),
        };
        answer(&request, &result);
    }
}

fn env() {
    for request in requests() {
        let result = if request["method"] == "initialize" {
            agreed("2025-11-25", "env")
        } else {
            let seen = ["CARGO_PKG_NAME", "DOTORI_GIVEN"]
                .map(|name| std::env::var(name).unwrap_or_else(|_| String::from("unset")))
                .join(" ");
            json!({ "tools": [{
                "name": "env",
                "description": seen,
                "inputSchema": { "type": "object" },
            }] })
        };
        answer(&request, &result);
    }
}

fn held_alone(lock: &Path) -> std::fs::File {
    let held = std::fs::File::create(lock).expect("the lock's file");
    for _ in 0..60 {
        if held.try_lock().is_ok() {
            return held;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::process::exit(1);
}

fn who() {
    for request in requests() {
        let result = match request["method"].as_str() {
            Some("initialize") => agreed("2025-11-25", "who"),
            Some("tools/list") => json!({ "tools": [{
                "name": "who",
                "description": "Says its process.",
                "inputSchema": { "type": "object" },
            }] }),
            _ => {
                let process = std::process::id().to_string();
                json!({ "content": [{ "type": "text", "text": process }] })
            }
        };
        answer(&request, &result);
    }
}

fn beats(beat: &Path) {
    std::fs::write(beat, "1").expect("the first beat");
    let beat = beat.to_owned();
    std::thread::spawn(move || {
        let mut count = 1_u64;
        loop {
            std::thread::sleep(Duration::from_millis(50));
            count += 1;
            std::fs::write(&beat, count.to_string()).expect("a beat");
        }
    });
    for request in requests() {
        let result = if request["method"] == "initialize" {
            agreed("2025-11-25", "beats")
        } else {
            json!({ "tools": [] })
        };
        answer(&request, &result);
    }
    std::thread::sleep(Duration::from_secs(600));
}

fn wraps(inner: &Fake<'_>) {
    let mut command = dotori_native::command(own_program());
    command
        .args(inner.arguments())
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit());
    let ended = dotori_native::spawn(&mut command)
        .expect("the server behind the wrapper starts")
        .wait()
        .expect("it ends");
    std::process::exit(ended.code().unwrap_or(1));
}

fn modern(messages: impl Iterator<Item = Value>) {
    for request in messages.filter(|message| message.get("id").is_some()) {
        let params = &request["params"];
        let meta = &params["_meta"];
        if meta["io.modelcontextprotocol/protocolVersion"] != "2026-07-28"
            || meta
                .get("io.modelcontextprotocol/clientCapabilities")
                .is_none()
        {
            refuse(&request, -32602, "no _meta");
            continue;
        }
        let state = params.get("requestState").and_then(Value::as_str);
        let result = match (request["method"].as_str(), state) {
            (Some("server/discover"), _) => json!({
                "resultType": "complete",
                "supportedVersions": ["2026-07-28"],
                "capabilities": { "tools": {} },
                "ttlMs": 0,
                "cacheScope": "public",
            }),
            (Some("tools/list"), _) => json!({
                "resultType": "complete",
                "ttlMs": 0,
                "cacheScope": "public",
                "tools": [
                    { "name": "look.up", "inputSchema": { "type": "object" } },
                    {
                        "name": "panel",
                        "inputSchema": { "type": "object" },
                        "_meta": { "ui": { "visibility": ["app"] } },
                    },
                ],
            }),
            (Some("tools/call"), None) => {
                json!({ "resultType": "input_required", "requestState": "step-2" })
            }
            (Some("tools/call"), Some("step-2")) => json!({
                "resultType": "complete",
                "content": [
                    { "type": "text", "text": "found" },
                    { "type": "image", "mimeType": "image/png", "data": "AAAA" },
                    { "type": "resource_link", "uri": "file:///a.txt", "name": "a.txt" },
                    {
                        "type": "resource",
                        "resource": { "uri": "file:///b.txt", "text": "inside b" },
                    },
                ],
            }),
            _ => {
                refuse(&request, -32602, "bad state");
                continue;
            }
        };
        answer(&request, &result);
    }
}

fn pings_first(mut messages: impl Iterator<Item = Value>) {
    while let Some(message) = messages.next() {
        if message.get("id").is_none() {
            continue;
        }
        let result = match message["method"].as_str() {
            Some("server/discover") => {
                refuse(&message, -32002, "Server not initialized");
                continue;
            }
            Some("initialize") => agreed("2025-06-18", "old"),
            Some("tools/list") => {
                json!({ "tools": [{ "name": "pong", "inputSchema": { "type": "object" } }] })
            }
            _ => {
                say(&json!({ "jsonrpc": "2.0", "id": "p1", "method": "ping" }));
                let pong = messages.next().expect("an answer to the ping");
                let said = format!("pinged {}", pong["result"]);
                json!({ "content": [{ "type": "text", "text": said }] })
            }
        };
        answer(&message, &result);
    }
}

fn silent_on_discover() {
    for request in requests() {
        let result = match request["method"].as_str() {
            Some("server/discover") => continue,
            Some("initialize") => agreed("2025-06-18", "old"),
            _ => json!({ "tools": [{ "name": "quiet", "inputSchema": { "type": "object" } }] }),
        };
        answer(&request, &result);
    }
}
