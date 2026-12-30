//! A stand-in for Claude Code that the demo registers as a sub-session provider, so a job handed
//! to it shows its steps in the real windows without a real agent or model. It speaks Claude
//! Code's stream-json on its standard input and output: for each message it reads, it calls a
//! few made-up tools a couple of seconds apart, leaves a picture and a document in the folder
//! `--add-dir` names, and then gives a made-up result. It never runs what its tools name. With `DEMO_LIMIT` set,
//! it runs out of usage for two hours instead, after its first steps. Usage: as the provider's command, `<target>/debug/examples/demo_agent`.

use std::io::BufRead;
use std::io::Write;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

const PAUSE: Duration = Duration::from_millis(2500);
const PICTURE: &[u8] = include_bytes!("../../../.github/assets/chat.ko.png");
const DOCUMENT: &str =
    "# 이번 주 날씨\n\n- 월요일부터 수요일까지 맑아요.\n- 목요일 오후에 비가 와요.\n";

fn said(out: &mut impl Write, message: &Value) {
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

fn tool(name: &str, input: Value) -> Value {
    json!({
        "type": "assistant",
        "message": { "content": [{ "type": "tool_use", "id": name, "name": name, "input": input }] },
    })
}

fn out_of_usage() -> [Value; 2] {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    [
        json!({
            "type": "rate_limit_event",
            "rate_limit_info": {
                "status": "rejected",
                "resetsAt": now + 2 * 60 * 60,
                "rateLimitType": "five_hour",
                "isUsingOverage": false,
            },
        }),
        json!({
            "type": "result",
            "subtype": "success",
            "is_error": true,
            "api_error_status": 429,
            "result": "You've hit your 5-hour limit",
        }),
    ]
}

fn main() {
    if std::env::args().any(|argument| argument == "--version") {
        println!("2.1.0 (Claude Code)");
        return;
    }
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            return;
        };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if message["type"] != "user" {
            continue;
        }
        let steps = [
            tool("WebSearch", json!({ "query": "서울 이번 주 날씨" })),
            tool(
                "mcp__dotori__fetch_url",
                json!({ "url": "https://www.weather.example/seoul/week" }),
            ),
            tool("WebSearch", json!({ "query": "서울 미세먼지 예보" })),
            tool("mcp__claude_ai_Calendar__list_events", json!({})),
            tool("mcp__claude_ai_Calendar__get_event", json!({})),
            tool("Task", json!({ "prompt": "" })),
            tool(
                "Write",
                json!({ "file_path": "/tmp/날씨.md", "content": "" }),
            ),
        ];
        let limited = std::env::var_os("DEMO_LIMIT").is_some();
        for step in steps.iter().take(if limited { 3 } else { steps.len() }) {
            std::thread::sleep(PAUSE);
            said(&mut out, step);
        }
        std::thread::sleep(PAUSE);
        if limited {
            for message in out_of_usage() {
                said(&mut out, &message);
            }
            continue;
        }
        for folder in std::env::args().filter_map(|argument| {
            argument
                .strip_prefix("--add-dir=")
                .map(std::path::PathBuf::from)
        }) {
            let _ = std::fs::write(folder.join("날씨.png"), PICTURE);
            let _ = std::fs::write(folder.join("날씨.md"), DOCUMENT);
        }
        said(
            &mut out,
            &json!({
                "type": "result",
                "subtype": "success",
                "is_error": false,
                "result": "월요일부터 수요일까지 맑고, 목요일 오후에 비가 와요.",
            }),
        );
    }
}
