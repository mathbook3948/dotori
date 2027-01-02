//! A fake OpenAI-compatible model that plays one fixed conversation, for the end-to-end test and
//! the demo an agent runs to look at the windows.

use std::net::SocketAddr;

use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;

/// What the fake model asks for, and the command it asks to run.
#[derive(Clone, Debug, Default)]
pub struct Script {
    pub command: String,
    /// What the command does, as the card shows it.
    pub purpose: String,
    /// The PC the command names, when the owner has more than one.
    pub pc: Option<String>,
    pub think: std::time::Duration,
    pub tools: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    /// Each tool whose result the model was called with, in order.
    pub results: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    /// The first request of the conversation, as dotori sent it.
    pub first: std::sync::Arc<std::sync::OnceLock<Value>>,
    /// What dotori asked for besides the conversation, in order, for a test to wait on.
    pub asked: std::sync::Arc<tokio::sync::watch::Sender<Vec<Ask>>>,
}

/// A request that is not part of the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The models the provider serves, which dotori asks for once it uses this model.
    Models,
    /// The facts in one part of the record.
    Facts,
}

/// Set to a file path to keep each last message and answer there, one JSON object per line.
pub const LOG: &str = "DOTORI_FAKE_MODEL_LOG";
/// The day the reminder is set for. Far ahead, so it never comes due while the script runs.
pub const REMINDER_DATE: &str = "2099-12-31";
/// The reply after the reminder is set.
pub const REMINDED: &str = "알겠어요. 내일 아침 8시에 치과 예약을 알려 드릴게요.";
/// The reply after the week is searched.
pub const LISTED: &str = "이번 주 일정이에요.\n\n- **화 10:00** 디자인 리뷰\n- **수 13:00** 민지 님과 점심\n- **목 10:30** 치과, 아침 8시에 알려 드려요";
/// The fact the owner asks to keep.
pub const FACT: &str = "커피는 아이스로 마신다";
/// The reply after the fact is kept.
pub const KEPT: &str = "기억할게요.";
/// The reply once the fact is attached to the question or a search finds it.
pub const RECALLED: &str = "커피는 아이스로 드시죠.";
/// The instruction the owner gives.
pub const INSTRUCTION: &str = "나를 민수 님이라고 불러 줘";
/// The reply after the instruction is kept.
pub const INSTRUCTED: &str = "앞으로 민수 님이라고 부를게요.";
/// The reply to a hello once the request carries the instruction.
pub const ADDRESSED: &str = "민수 님, 무엇을 도와 드릴까요?";
/// The reply after the command ran.
pub const RAN: &str = "실행했어요.";
/// The tool of the connector the owner keeps notes with, what its program answers with, the reply
/// then, and the reply while the request offers no such tool.
pub const NOTE_TOOL: &str = "notes__add";
pub const NOTED_BY: &str = "kept by the program";
pub const NOTED: &str = "메모해 두었어요.";
pub const NO_NOTES: &str = "메모할 도구가 없어요.";
/// Why the judge stopped a command.
pub const BLOCKED: &str = "It writes a file nobody asked for.";
/// The reply after the judge stopped the command.
pub const STOPPED: &str = "그 명령은 실행하지 않았어요.";
/// The reply after a command was cut off with dotori.
pub const UNKNOWN: &str = "실행하다가 멈췄어요. 끝났는지 확인해 볼게요.";
/// The reply once the PC that ran a cut-off command says how it went.
pub const CAME_LATE: &str = "확인했어요. 끝까지 실행됐어요.";
/// The reply while a command goes on past its call, and the one once dotori stopped under it.
pub const GOES_ON: &str = "실행하고 있어요. 끝나면 알려 드릴게요.";
pub const STOPPED_UNDER: &str = "dotori가 꺼지면서 명령도 멈췄어요.";
/// The reply after the owner declined the command.
pub const SKIPPED: &str = "알겠어요, 실행하지 않을게요.";
/// The reply to anything else.
pub const OTHER: &str = "알겠어요. 바로 확인해 볼게요.";
/// What the reply to a question about the summary starts with, when the request carries one.
pub const CARRIED: &str = "이어 온 요약: ";
/// Said to the model, makes it fail once with a 404, until its request carries that failure.
pub const BREAKS: &str = "고장 테스트";
/// The skill the demo asks to write, change and remove.
pub fn skill() -> Value {
    json!({
        "name": "expense-report",
        "description": "경비 보고서를 올려요. 주인이 영수증을 보내 주면 써요.",
        "body": "# 경비 보고서\n\n영수증을 받으면 이 순서로 해요.\n\n1. 재무 포털을 열어요.\n2. 금고의 계정으로 로그인해요.\n3. 영수증을 하나씩 붙여요.\n\n## 주의\n\n- 금액이 **50만 원**을 넘으면 먼저 주인에게 물어봐요.\n- 날짜는 `YYYY-MM-DD`로 적어요."
    })
}
/// The greeting the first conversation starts with.
pub const SECRET_KEPT: &str = "Todoist 토큰을 금고에 맡겼어요.";
pub const CONNECTOR_ADDED: &str = "커넥터를 연결했어요. 이제 그 도구를 쓸 수 있어요.";
pub const ROUTINE_ALLOWED: &str = "할 일 루틴이 이제 Todoist 토큰으로 돌아요.";
pub const VAULT_CHECK: &str = "async function check({ vault }) { vault('todoist').secret(); }";

pub const GREETED: &str = "안녕하세요. 개인 비서 Dotori예요.";
/// What dotori says when it sends the owner [`report`] as a file.
pub const SENT_FILE: &str = "정리한 보고서를 보내 드려요.";
/// The job dotori hands out when the owner asks it to hand one off, and what it says once the job
/// comes back.
pub const HANDED_TITLE: &str = "이번 주 날씨 정리";
pub const HANDED_BACK: &str = "정리했어요. 목요일 오후에만 비가 와요.";

/// What the fake model says before the jobs it listed when the owner asks how far one got.
pub const HOW_FAR: &str = "맡긴 일이에요. ";

/// What the fake model says before what it read in the document the owner sent.
pub const READ: &str = "문서 내용이에요. ";

/// What the fake model says with the last file of the conversation when the owner wants it back.
pub const FILE_BACK: &str = "말씀하신 파일이에요.";

/// The file the fake model sends the owner when asked for something as a file, written fresh
/// each time it is named.
pub fn report() -> std::path::PathBuf {
    let path = std::env::temp_dir().join("dotori-fake-model-report.pdf");
    std::fs::write(&path, b"%PDF-1.7 a report").expect("the report is written");
    path
}

/// Serves the script on a free local port until the runtime ends.
pub async fn start(script: Script) -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let script = script.clone();
            tokio::spawn(async move {
                let _ = serve(stream, &script).await;
            });
        }
    });
    address
}

async fn serve(mut stream: TcpStream, script: &Script) -> std::io::Result<()> {
    let mut read = Vec::new();
    let mut buffer = [0u8; 8192];
    let body = loop {
        let got = stream.read(&mut buffer).await?;
        if got == 0 {
            return Ok(());
        }
        read.extend_from_slice(&buffer[..got]);
        if let Some(end) = read.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&read[..end]).to_lowercase();
            let length: usize = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(0);
            if read.len() >= end + 4 + length {
                break read[end + 4..end + 4 + length].to_vec();
            }
        }
    };
    let asked: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let line = String::from_utf8_lossy(&read)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    if line.contains("/models ") {
        script.asked.send_modify(|asked| asked.push(Ask::Models));
    }
    if line.contains("/embeddings ") {
        return answer_raw(&mut stream, &embeddings(&asked)).await;
    }
    if asks_for_facts(&asked) {
        script.asked.send_modify(|asked| asked.push(Ask::Facts));
    }
    let names = asked["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_owned));
    if let Ok(mut seen) = script.tools.lock() {
        for name in names {
            if !seen.contains(&name) {
                seen.push(name);
            }
        }
    }
    if asked["tool_choice"]["function"].is_null() && !asked["tools"].is_null() {
        let _ = script.first.set(asked.clone());
    }
    tokio::time::sleep(script.think).await;
    if breaks(&asked) {
        return answer_status(&mut stream, "404 Not Found", "404 page not found").await;
    }
    let message = answer(&asked, script);
    if let Some(log) = std::env::var_os(LOG) {
        let line = json!({ "last": asked["messages"].as_array().and_then(|all| all.last()), "answer": message });
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .and_then(|mut file| {
                std::io::Write::write_all(&mut file, format!("{line}\n").as_bytes())
            });
    }
    let out = json!({
        "id": "fake",
        "object": "chat.completion",
        "choices": [{ "index": 0, "message": message, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 1, "completion_tokens": 1 }
    });
    answer_raw(&mut stream, &out).await
}

fn asks_for_facts(asked: &Value) -> bool {
    asked["tool_choice"]["function"]["name"] == "add_facts"
}

/// Whether the owner's last words ask for the failure and the request does not carry it yet.
fn breaks(asked: &Value) -> bool {
    let messages = asked["messages"].as_array().cloned().unwrap_or_default();
    let carried = messages
        .iter()
        .any(|message| text_of(message).contains("model_failed"));
    let asks = messages
        .last()
        .is_some_and(|last| text_of(last).contains(BREAKS));
    !asked["tools"].is_null() && asks && !carried
}

async fn answer_status(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await
}

async fn answer_raw(stream: &mut TcpStream, out: &Value) -> std::io::Result<()> {
    let out = out.to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}",
        out.len()
    );
    stream.write_all(response.as_bytes()).await
}

/// Vectors in the OpenAI `/embeddings` shape that put whatever is about coffee close together.
fn embeddings(asked: &Value) -> Value {
    let data: Vec<Value> = asked["input"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, text)| {
            let coffee = if text.as_str().unwrap_or_default().contains("커피") {
                1.0
            } else {
                0.0
            };
            json!({ "index": index, "embedding": [coffee, 0.1] })
        })
        .collect();
    json!({ "data": data })
}

const STILL_RUNS: &str = "goes on by itself";

/// What a summary asked at the end of the main conversation says before the message it stops at.
const SUMMARY_STOPS_BEFORE: &str = "The summary stops before this message:";

/// The summary of a conversation of `count` messages.
pub fn summary(count: usize) -> String {
    format!("Summary of {count} messages.")
}

/// The next message of the script, given the conversation so far.
pub fn answer(asked: &Value, script: &Script) -> Value {
    let messages = asked["messages"].as_array().cloned().unwrap_or_default();
    let owner = messages
        .iter()
        .flat_map(|message| heard(&text_of(message)))
        .filter(|said| said.channel == "app")
        .map(|said| said.thread)
        .next_back();
    let guides = |message: &&Value| {
        let text = text_of(message);
        text.starts_with("<next ")
            && !["<message ", "<decided_call "]
                .iter()
                .any(|tag| text.contains(tag))
    };
    let Some(last) = messages.iter().rev().find(|message| !guides(message)) else {
        return done();
    };
    if asks_for_facts(asked) {
        let messages = extracted(&text_of(last));
        let entities = if messages.iter().all(|message| message["facts"] == json!([])) {
            json!([])
        } else {
            json!([{ "id": "n1", "kind": "thing", "name": "커피" }])
        };
        return call(
            "add_facts",
            json!({ "entities": entities, "messages": messages }),
        );
    }
    if asked["tool_choice"]["function"]["name"] == "answer_review" {
        let blocked = text_of(last).contains("blocked.txt");
        return call(
            "answer_review",
            json!({
                "why": if blocked { BLOCKED } else { "It prints a line." },
                "verdict": if blocked { "block" } else { "allow" },
            }),
        );
    }
    if asked["tools"].is_null() {
        let count = text_of(last).matches("<message ").count();
        return json!({ "role": "assistant", "content": summary(count) });
    }
    if let Some((before, kept)) = text_of(last).split_once(SUMMARY_STOPS_BEFORE) {
        let earlier: String = messages[..messages.len() - 1]
            .iter()
            .map(text_of)
            .chain([before.to_owned()])
            .collect();
        let count = earlier
            .split(kept.trim())
            .next()
            .unwrap_or_default()
            .matches("<message ")
            .count();
        return json!({ "role": "assistant", "content": summary(count) });
    }
    let to_owner = |text: &str| match owner {
        Some(thread) => call(
            "say",
            json!({ "thread": thread, "text": text, "done": true }),
        ),
        None => done(),
    };
    match last["role"].as_str() {
        Some("tool") => {
            let called = messages
                .iter()
                .rev()
                .find_map(|message| message["tool_calls"].as_array()?.last().cloned())
                .and_then(|call| {
                    let function = &call["function"];
                    let through = function["arguments"]
                        .as_str()
                        .filter(|_| function["name"] == "call_tool")
                        .and_then(|given| serde_json::from_str::<Value>(given).ok());
                    let name = match &through {
                        Some(given) => &given["name"],
                        None => &function["name"],
                    };
                    name.as_str().map(str::to_owned)
                });
            if let (Some(called), Ok(mut results)) = (&called, script.results.lock()) {
                results.push(called.clone());
            }
            let result = text_of(last);
            match called.as_deref() {
                Some("add_fact") if result.contains("Kept as fact ") => to_owner(KEPT),
                Some("add_fact") => to_owner(&result),
                Some("read_tools") if result.contains("# save_routine") => reminder(),
                Some("save_routine") => to_owner(REMINDED),
                Some("edit_instructions")
                    if result.contains("Kept as the owner's instructions") =>
                {
                    to_owner(INSTRUCTED)
                }
                Some("edit_instructions") => to_owner(&result),
                Some("search_memory") if result.contains("[fact ") && result.contains(FACT) => {
                    to_owner(RECALLED)
                }
                Some("search_memory") => to_owner(LISTED),
                Some("read_document") => to_owner(&format!("{READ}{result}")),
                Some("list_jobs") => to_owner(&format!("{HOW_FAR}{result}")),
                Some("run_shell") if result.contains("exit code: 0") => to_owner(RAN),
                Some("run_shell") if result.contains(STILL_RUNS) => to_owner(GOES_ON),
                Some("run_shell") if result.contains(BLOCKED) => to_owner(STOPPED),
                Some("run_shell") if result.contains("not known whether it was done") => {
                    to_owner(UNKNOWN)
                }
                _ => done(),
            }
        }
        Some("user") => {
            let text = text_of(last);
            if text.contains("<late_tool_result ") && text.contains("exit code: 0") {
                return to_owner(CAME_LATE);
            }
            if text.contains("<late_tool_result ")
                && ["stopped while this command", "dotori on that PC quit"]
                    .iter()
                    .any(|why| text.contains(why))
            {
                return to_owner(STOPPED_UNDER);
            }
            if text.contains("<sub_session ") {
                let files: Vec<&str> = text
                    .split("<file path=\"")
                    .skip(1)
                    .filter_map(|rest| rest.split('"').next())
                    .collect();
                return match owner {
                    Some(thread) if !files.is_empty() => call(
                        "say",
                        json!({ "thread": thread, "text": HANDED_BACK, "files": files }),
                    ),
                    _ => to_owner(HANDED_BACK),
                };
            }
            if text.contains("<decided_call") {
                if text.contains("gave the secret") {
                    return to_owner(SECRET_KEPT);
                }
                if text.contains("added the connector") {
                    return to_owner(CONNECTOR_ADDED);
                }
                if text.contains("Set up the routine") {
                    return to_owner(ROUTINE_ALLOWED);
                }
                if text.contains(NOTED_BY) {
                    return to_owner(NOTED);
                }
                if text.contains("declined") {
                    return to_owner(SKIPPED);
                }
                if text.contains(STILL_RUNS) {
                    return to_owner(GOES_ON);
                }
                if text.contains("not known whether it was done") {
                    return to_owner(UNKNOWN);
                }
                return to_owner(RAN);
            }
            let Some(said) = heard(&text).pop() else {
                return done();
            };
            if said.channel == "greeting" {
                return call(
                    "say",
                    json!({ "thread": said.thread, "text": GREETED, "done": true }),
                );
            }
            if said.text.contains("요약")
                && let Some(carried) = carried_summary(&messages)
            {
                return to_owner(&format!("{CARRIED}{carried}"));
            }
            if said.text.contains("치과") {
                return call("read_tools", json!({ "names": ["save_routine"] }));
            }
            if said.text.contains("기억해") {
                return call(
                    "add_fact",
                    json!({ "text": FACT, "about": [{ "kind": "thing", "name": "커피" }] }),
                );
            }
            if said.text.contains("할 일 루틴") {
                return call_rare(
                    "save_routine",
                    json!({
                        "name": "할 일",
                        "description": "오늘 할 일을 알려 줘요",
                        "task": "오늘 할 일을 알려 주기",
                        "schedule": { "every_minutes": 30 },
                        "secrets": ["todoist"],
                        "check": VAULT_CHECK
                    }),
                );
            }
            if said.text.contains("메모") {
                let offered = asked["tools"].as_array().is_some_and(|tools| {
                    tools
                        .iter()
                        .any(|tool| tool["function"]["name"] == NOTE_TOOL)
                });
                if !offered {
                    return to_owner(NO_NOTES);
                }
                return call(NOTE_TOOL, json!({ "text": "우유" }));
            }
            if said.text.contains("커넥터") {
                return call_rare(
                    "ask_owner_to_add",
                    json!({
                        "what": "connector",
                        "name": "local",
                        "address": "http://127.0.0.1:9/mcp",
                        "token": true
                    }),
                );
            }
            if said.text.contains("토큰") {
                return call_rare(
                    "ask_owner_to_add",
                    json!({ "what": "secret", "name": "todoist", "hosts": ["api.todoist.com"] }),
                );
            }
            if said.text.contains("불러") {
                return call(
                    "edit_instructions",
                    json!({ "from": "", "to": INSTRUCTION }),
                );
            }
            if said.text.contains("안녕") {
                let instructed = messages.iter().any(|message| {
                    message["role"] == "system" && text_of(message).contains(INSTRUCTION)
                });
                return to_owner(if instructed { ADDRESSED } else { OTHER });
            }
            if said.text.contains("커피") {
                if text.contains("<attached>") && text.contains(FACT) {
                    return to_owner(RECALLED);
                }
                return call("search_memory", json!({ "query": "커피 아이스" }));
            }
            let named_in = |text: &str, name: &str| {
                let tag = text.rsplit_once("<file ")?.1;
                let value = tag.split_once(&format!("{name}=\""))?.1;
                Some(value.split_once('"')?.0.to_owned())
            };
            if said.text.contains("파일 돌려줘") {
                let told: String = messages.iter().map(text_of).collect();
                return call(
                    "say",
                    json!({
                        "thread": owner,
                        "text": FILE_BACK,
                        "files": [{ "path": named_in(&told, "path"), "pc": named_in(&told, "pc") }],
                        "done": true,
                    }),
                );
            }
            if said.text.contains("문서") {
                let named = |name: &str| {
                    let tag = said.text.split_once("<file ")?.1;
                    let value = tag.split_once(&format!("{name}=\""))?.1;
                    Some(value.split_once('"')?.0.to_owned())
                };
                return call(
                    "read_document",
                    json!({ "path": named("path"), "pc": named("pc") }),
                );
            }
            if said.text.contains("일정") {
                return call("search_memory", json!({ "query": "이번 주 일정" }));
            }
            if said.text.contains("파일로") {
                return call(
                    "say",
                    json!({
                        "thread": said.thread,
                        "text": SENT_FILE,
                        "files": [report().to_string_lossy()],
                        "done": true,
                    }),
                );
            }
            if said.text.contains("어디까지") {
                return call("list_jobs", json!({}));
            }
            if said.text.contains("맡겨") {
                return call(
                    "delegate",
                    json!({
                        "title": HANDED_TITLE,
                        "brief": "Search this week's weather in Seoul and list it by day.",
                    }),
                );
            }
            if said.text.contains("스킬 만들") {
                return call_rare("save_skill", skill());
            }
            if said.text.contains("스킬 고쳐") {
                return call_rare(
                    "save_skill",
                    json!({
                        "edit": skill()["name"],
                        "changes": [{
                            "old": "3. 영수증을 하나씩 붙여요.",
                            "new": "3. 영수증을 PDF로 하나씩 붙여요.\n4. 제출을 누르고 접수 번호를 주인에게 알려요."
                        }]
                    }),
                );
            }
            if said.text.contains("스킬 지워") {
                return call_rare("remove_skill", json!({ "name": skill()["name"] }));
            }
            if said.text.contains("스킬 가져") {
                return call_rare(
                    "fetch_skill",
                    json!({ "url": "https://github.com/acme/skills/tree/main/pay" }),
                );
            }
            if said.text.contains("실행") || said.text.contains("옮겨") {
                return call(
                    "run_shell",
                    json!({ "pc": script.pc, "command": script.command, "purpose": script.purpose }),
                );
            }
            call(
                "say",
                json!({ "thread": said.thread, "text": OTHER, "done": true }),
            )
        }
        _ => done(),
    }
}

/// What extraction finds in `input`, for each of the owner's messages: the fact they ask to
/// keep, from one about coffee, and nothing from the others.
fn extracted(input: &str) -> Vec<Value> {
    input
        .split("<owner id=\"")
        .skip(1)
        .filter_map(|owner| {
            let (id, rest) = owner.split_once('"')?;
            let said = rest.split("</owner>").next()?;
            let facts = if said.contains("커피") {
                json!([{ "text": FACT, "said": "stated", "scope": "life", "about": ["n1"] }])
            } else {
                json!([])
            };
            Some(json!({ "id": id, "facts": facts }))
        })
        .collect()
}

/// The last line of the summary a request carries before the conversation.
fn carried_summary(messages: &[Value]) -> Option<String> {
    messages.iter().find_map(|message| {
        let text = text_of(message);
        let from = text.find("<earlier_conversation_summary>")?;
        let body = text[from..]
            .split("</earlier_conversation_summary>")
            .next()?;
        body.lines().last().map(str::to_owned)
    })
}

fn done() -> Value {
    json!({ "role": "assistant", "content": null })
}

fn call(name: &str, arguments: Value) -> Value {
    json!({
        "role": "assistant",
        "content": null,
        "tool_calls": [{
            "id": format!("call_{name}"),
            "type": "function",
            "function": { "name": name, "arguments": arguments.to_string() }
        }]
    })
}

/// Calls a tool dotori lists by name alone.
fn call_rare(name: &str, input: Value) -> Value {
    let mut message = call("call_tool", json!({ "name": name, "input": input }));
    message["tool_calls"][0]["id"] = json!(format!("call_{name}"));
    message
}

fn reminder() -> Value {
    call_rare(
        "save_routine",
        json!({
            "name": "치과 알림",
            "description": "치과 예약을 알려 줘요",
            "task": "오전 10시 30분 치과 예약을 알려 주기",
            "schedule": { "date": REMINDER_DATE, "at": "08:00" }
        }),
    )
}

fn text_of(message: &Value) -> String {
    match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

struct Heard {
    thread: u64,
    channel: String,
    text: String,
}

fn heard(text: &str) -> Vec<Heard> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("<message ") {
        rest = &rest[at + "<message ".len()..];
        let Some(open) = rest.find(">\n") else {
            break;
        };
        let tag = &rest[..open];
        let attribute = |name: &str| {
            let key = format!("{name}=\"");
            let start = tag.find(&key)? + key.len();
            let end = tag[start..].find('"')? + start;
            Some(tag[start..end].to_owned())
        };
        let body = &rest[open + 2..];
        let said = body.split("\n</message>").next().unwrap_or(body).to_owned();
        if let Some(thread) = attribute("thread").and_then(|thread| thread.parse().ok()) {
            found.push(Heard {
                thread,
                channel: attribute("channel").unwrap_or_default(),
                text: said,
            });
        }
    }
    found
}
