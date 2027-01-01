use std::time::Duration;

use dotori_core::sub_session::JobLine;
use dotori_core::sub_session::Step;
use dotori_core::sub_session::SubSessionOutcome;

use super::super::AllowAll;
use super::super::Asker;
use super::super::McpAddress;
use super::super::fake;
use super::super::fake::Answer;
use super::super::fake::Protocol;
use super::super::fake::Recorded;
use super::super::fake::Setup;
use super::super::fake::address;
use super::super::fake::method;
use super::super::fake::sent;
use super::*;

fn reply(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn update(update: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": "s1", "update": update },
    })
}

fn chunk(text: &str, message: &str) -> Value {
    update(json!({
        "sessionUpdate": "agent_message_chunk",
        "messageId": message,
        "content": { "type": "text", "text": text },
    }))
}

fn started(http: bool) -> Value {
    json!({
        "protocolVersion": 1,
        "agentCapabilities": { "mcpCapabilities": { "http": http } },
    })
}

fn opened() -> Value {
    json!({
        "sessionId": "s1",
        "configOptions": [{
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": "a/one",
            "options": [{ "value": "a/one", "name": "One" }, { "value": "b/two", "name": "Two" }],
        }],
    })
}

async fn talk(
    approver: &dyn Asker,
    mcp: Option<&McpAddress>,
    model: Option<&str>,
    silence: Duration,
    answer: Answer,
) -> (SubSessionOutcome, Vec<Value>) {
    let setup = Setup {
        protocol: Protocol::Acp,
        approver,
        mcp,
        outbox: None,
        model,
        silence,
        inbox: JobLine::new().1,
    };
    fake::talk(setup, answer).await
}

fn working(http: bool, mut on_prompt: impl FnMut(&Value) -> Vec<Value> + Send + 'static) -> Answer {
    Box::new(move |message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(&id, started(http))],
            "session/new" => vec![reply(&id, opened())],
            "session/set_config_option" => vec![reply(&id, json!({}))],
            _ => on_prompt(message),
        }
    })
}

#[tokio::test]
async fn a_session_gives_the_last_message_after_the_last_tool_call() {
    let approver = Recorded::new(true);
    let mut prompt_id = Value::Null;
    let answer = working(true, move |message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        if method(message) == "session/prompt" {
            prompt_id = id;
            return vec![
                chunk("Let me look.", "m1"),
                update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "ls" })),
                json!({
                    "jsonrpc": "2.0",
                    "id": 90,
                    "method": "session/request_permission",
                    "params": {
                        "sessionId": "s1",
                        "toolCall": {
                            "toolCallId": "t1",
                            "title": "Remove old.txt",
                            "kind": "delete",
                            "rawInput": { "path": "old.txt" },
                            "locations": [{ "path": "/w/old.txt" }],
                        },
                        "options": [
                            { "optionId": "no", "name": "Reject", "kind": "reject_once" },
                            { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
                        ],
                    },
                }),
            ];
        }
        if message.get("id") == Some(&json!(90)) {
            return vec![
                chunk("Tidied", "m2"),
                chunk(" it.", "m2"),
                reply(&prompt_id, json!({ "stopReason": "end_turn" })),
            ];
        }
        Vec::new()
    });
    let (outcome, heard) = talk(
        &approver,
        Some(&address()),
        Some("b/two"),
        Duration::from_secs(10),
        answer,
    )
    .await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Tidied it."))
    );
    let asked = approver.asked.lock().expect("unpoisoned").clone();
    assert_eq!(
        asked,
        vec![PermissionAsk {
            title: String::from("Remove old.txt"),
            kind: Some(String::from("delete")),
            input: Some(json!({ "path": "old.txt" })),
            paths: vec![String::from("/w/old.txt")],
        }]
    );
    let answered = heard
        .iter()
        .find(|message| message.get("id") == Some(&json!(90)))
        .expect("the permission was answered");
    assert_eq!(
        answered["result"]["outcome"],
        json!({ "outcome": "selected", "optionId": "yes" })
    );
    let server = &sent(&heard, "session/new")["params"]["mcpServers"][0];
    assert_eq!(server["type"], "http");
    assert_eq!(server["url"], "http://127.0.0.1:4000/mcp");
    assert_eq!(server["headers"][0]["value"], "Bearer secret");
    let model = &sent(&heard, "session/set_config_option")["params"];
    assert_eq!(model["configId"], "model");
    assert_eq!(model["value"], "b/two");
    let prompt = sent(&heard, "session/prompt")["params"]["prompt"][0]["text"]
        .as_str()
        .expect("text");
    assert!(
        prompt.starts_with("Be a sub-session.\n\n# Tidy\n\nTidy the folder."),
        "{prompt}"
    );
}

#[tokio::test]
async fn a_refusal_picks_the_reject_option() {
    let approver = Recorded::new(false);
    let mut prompt_id = Value::Null;
    let answer = working(true, move |message| {
        if method(message) == "session/prompt" {
            prompt_id = message["id"].clone();
            return vec![json!({
                "jsonrpc": "2.0",
                "id": "p",
                "method": "session/request_permission",
                "params": {
                    "sessionId": "s1",
                    "toolCall": { "toolCallId": "t1" },
                    "options": [
                        { "optionId": "always", "name": "Always", "kind": "allow_always" },
                        { "optionId": "never", "name": "Never", "kind": "reject_always" },
                    ],
                },
            })];
        }
        if message.get("id") == Some(&json!("p")) {
            return vec![
                chunk("Left it.", "m"),
                reply(&prompt_id, json!({ "stopReason": "end_turn" })),
            ];
        }
        Vec::new()
    });
    let (outcome, heard) = talk(&approver, None, None, Duration::from_secs(10), answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Left it."))
    );
    let answered = heard
        .iter()
        .find(|message| message.get("id") == Some(&json!("p")))
        .expect("answered");
    assert_eq!(answered["result"]["outcome"]["optionId"], "never");
    assert_eq!(
        sent(&heard, "session/new")["params"]["mcpServers"],
        json!([])
    );
}

#[tokio::test]
async fn an_agent_that_takes_no_http_server_cannot_reach_dotoris_tools() {
    let (outcome, _) = talk(
        &AllowAll,
        Some(&address()),
        None,
        Duration::from_secs(10),
        working(false, |_| Vec::new()),
    )
    .await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("no MCP server over HTTP")),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn a_missing_sign_in_or_model_says_so() {
    let unsigned: Answer = Box::new(|message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(&id, started(true))],
            _ => vec![json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32000, "message": "Authentication required" },
            })],
        }
    });
    let (outcome, _) = talk(&AllowAll, None, None, Duration::from_secs(10), unsigned).await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("not signed in")),
        "{outcome:?}"
    );
    let (outcome, _) = talk(
        &AllowAll,
        None,
        Some("c/three"),
        Duration::from_secs(10),
        working(true, |_| Vec::new()),
    )
    .await;
    assert!(
        matches!(&outcome, SubSessionOutcome::NoModel(why) if why.contains("has no model c/three")),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn an_agent_with_its_own_system_prompt_gets_dotoris_there() {
    let mut answer = working(true, |message| {
        if method(message) == "session/prompt" {
            return vec![
                chunk("ok", "m"),
                reply(&message["id"], json!({ "stopReason": "end_turn" })),
            ];
        }
        Vec::new()
    });
    let answer: Answer = Box::new(move |message| {
        if method(message) == "initialize" {
            return vec![reply(
                &message["id"],
                json!({
                    "protocolVersion": 1,
                    "agentCapabilities": { "sessionCapabilities": { "systemPrompt": {} } },
                }),
            )];
        }
        answer(message)
    });
    let (outcome, heard) = talk(&AllowAll, None, None, Duration::from_secs(10), answer).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("ok")));
    let system = &sent(&heard, "session/new")["params"]["systemPrompt"];
    assert_eq!(system["mode"], "append");
    assert_eq!(system["content"][0]["text"], "Be a sub-session.");
    let prompt = &sent(&heard, "session/prompt")["params"]["prompt"][0]["text"];
    assert_eq!(prompt, "# Tidy\n\nTidy the folder.");
}

#[tokio::test]
async fn a_session_silent_after_its_last_tool_call_gives_no_answer() {
    let answer = working(true, move |message| {
        if method(message) != "session/prompt" {
            return Vec::new();
        }
        vec![
            chunk("I will fix the file now.", "m1"),
            update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "edit" })),
            update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "t1",
                "status": "completed",
            })),
            reply(&message["id"], json!({ "stopReason": "end_turn" })),
        ]
    });
    let (outcome, _) = talk(&AllowAll, None, None, Duration::from_secs(60), answer).await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("no final answer")),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn an_answer_past_its_limit_says_it_was_cut() {
    let answer = working(true, move |message| {
        if method(message) != "session/prompt" {
            return Vec::new();
        }
        vec![
            chunk(&"a".repeat(600_000), "m1"),
            chunk(&"b".repeat(600_000), "m1"),
            chunk("c", "m1"),
            reply(&message["id"], json!({ "stopReason": "end_turn" })),
        ]
    });
    let (outcome, _) = talk(&AllowAll, None, None, Duration::from_secs(60), answer).await;
    let SubSessionOutcome::Finished(text) = outcome else {
        panic!("{outcome:?}");
    };
    assert!(text.starts_with(&"a".repeat(600_000)), "{}", text.len());
    assert!(
        text.ends_with("cut at 1 MiB.]"),
        "{}",
        &text[text.len() - 60..]
    );
}

#[tokio::test(start_paused = true)]
async fn a_silent_session_is_cancelled() {
    let mut prompt_id = Value::Null;
    let answer = working(true, move |message| {
        match method(message) {
            "session/prompt" => prompt_id = message["id"].clone(),
            "session/cancel" => {
                return vec![reply(&prompt_id, json!({ "stopReason": "cancelled" }))];
            }
            _ => {}
        }
        Vec::new()
    });
    let (outcome, heard) = talk(&AllowAll, None, None, Duration::from_millis(200), answer).await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("got stuck")),
        "{outcome:?}"
    );
    assert_eq!(sent(&heard, "session/cancel")["params"]["sessionId"], "s1");
}

#[tokio::test]
async fn a_request_dotori_does_not_offer_is_refused() {
    let mut prompt_id = Value::Null;
    let answer = working(true, move |message| {
        if method(message) == "session/prompt" {
            prompt_id = message["id"].clone();
            return vec![json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "fs/read_text_file",
                "params": { "sessionId": "s1", "path": "/etc/passwd" },
            })];
        }
        if message.get("id") == Some(&json!(7)) {
            return vec![
                chunk("fine", "m"),
                reply(&prompt_id, json!({ "stopReason": "end_turn" })),
            ];
        }
        Vec::new()
    });
    let (outcome, heard) = talk(&AllowAll, None, None, Duration::from_secs(10), answer).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("fine")));
    let refused = heard
        .iter()
        .find(|message| message.get("id") == Some(&json!(7)))
        .expect("answered");
    assert_eq!(refused["error"]["code"], -32601);
}

#[tokio::test]
async fn each_tool_call_the_agent_starts_is_heard_as_a_step() {
    let approver = Recorded::new(true);
    let answer = working(true, move |message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        if method(message) != "session/prompt" {
            return Vec::new();
        }
        vec![
            update(json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "t1",
                "title": "Read notes.md",
                "kind": "read",
                "locations": [{ "path": "/w/notes.md" }],
            })),
            update(
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed" }),
            ),
            update(
                json!({ "sessionUpdate": "tool_call", "toolCallId": "t2", "title": "ls -la", "kind": "execute" }),
            ),
            chunk("Done.", "m1"),
            reply(&id, json!({ "stopReason": "end_turn" })),
        ]
    });
    let (outcome, _) = talk(&approver, None, None, Duration::from_secs(5), answer).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    assert_eq!(
        *approver.steps.lock().expect("unpoisoned"),
        vec![Step::Read(String::from("notes.md")), Step::Run]
    );
}

#[tokio::test]
async fn resuming_prefers_session_resume_and_falls_back_to_session_load_without_replayed_steps() {
    let answer: Answer = Box::new(|message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(
                &id,
                json!({
                    "protocolVersion": 1,
                    "agentCapabilities": {
                        "loadSession": true,
                        "sessionCapabilities": { "resume": {} },
                    },
                }),
            )],
            "session/resume" => vec![reply(&id, json!({}))],
            "session/prompt" => vec![
                chunk("Resumed.", "m1"),
                reply(&id, json!({ "stopReason": "end_turn" })),
            ],
            _ => Vec::new(),
        }
    });
    let (resumed, heard) = fake::talk_reply(
        Setup {
            protocol: Protocol::Acp,
            approver: &AllowAll,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(5),
            inbox: JobLine::new().1,
        },
        Some("s-prev"),
        answer,
    )
    .await;
    assert_eq!(
        resumed.outcome,
        SubSessionOutcome::Finished(String::from("Resumed."))
    );
    assert_eq!(resumed.session.as_deref(), Some("s-prev"));
    let call = heard
        .iter()
        .find(|message| method(message) == "session/resume")
        .expect("session/resume called");
    assert_eq!(call["params"]["sessionId"], "s-prev");

    let approver = Recorded::new(true);
    let answer: Answer = Box::new(|message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(
                &id,
                json!({
                    "protocolVersion": 1,
                    "agentCapabilities": { "loadSession": true },
                }),
            )],
            "session/load" => vec![
                update(json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "old",
                    "title": "Read old.rs",
                    "kind": "read",
                    "locations": [{ "path": "/w/old.rs" }],
                })),
                chunk("Old answer.", "old-msg"),
                reply(&id, json!({})),
            ],
            "session/prompt" => vec![
                update(json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "new",
                    "title": "ls",
                    "kind": "execute",
                })),
                chunk("Loaded.", "m2"),
                reply(&id, json!({ "stopReason": "end_turn" })),
            ],
            _ => Vec::new(),
        }
    });
    let (loaded, _) = fake::talk_reply(
        Setup {
            protocol: Protocol::Acp,
            approver: &approver,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(5),
            inbox: JobLine::new().1,
        },
        Some("s-old"),
        answer,
    )
    .await;
    assert_eq!(
        loaded.outcome,
        SubSessionOutcome::Finished(String::from("Loaded."))
    );
    assert_eq!(
        *approver.steps.lock().expect("unpoisoned"),
        vec![Step::Run],
        "replayed history from session/load must not show as new steps"
    );

    let no_resume: Answer = Box::new(|message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(
                &id,
                json!({ "protocolVersion": 1, "agentCapabilities": {} }),
            )],
            _ => Vec::new(),
        }
    });
    let (failed, _) = fake::talk_reply(
        Setup {
            protocol: Protocol::Acp,
            approver: &AllowAll,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(5),
            inbox: JobLine::new().1,
        },
        Some("s-old"),
        no_resume,
    )
    .await;
    assert!(
        matches!(&failed.outcome, SubSessionOutcome::Failed(why) if why.contains("cannot resume")),
        "{failed:?}"
    );
    assert!(
        call["params"].get("systemPrompt").is_none(),
        "resume should not resend systemPrompt"
    );

    let fresh_no_resume: Answer = Box::new(|message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(
                &id,
                json!({ "protocolVersion": 1, "agentCapabilities": {} }),
            )],
            "session/new" => vec![reply(&id, json!({ "sessionId": "s-ephemeral" }))],
            "session/prompt" => vec![
                chunk("Done.", "m3"),
                reply(&id, json!({ "stopReason": "end_turn" })),
            ],
            _ => Vec::new(),
        }
    });
    let (ephemeral, _) = fake::talk_reply(
        Setup {
            protocol: Protocol::Acp,
            approver: &AllowAll,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(5),
            inbox: JobLine::new().1,
        },
        None,
        fresh_no_resume,
    )
    .await;
    assert_eq!(ephemeral.session, None);
}

#[tokio::test]
async fn dotori_mcp_permission_requests_are_allowed_without_asking_the_owner() {
    let run_calls = |agent: CodingAgent, with_mcp: bool, calls: Vec<(u64, Value)>| async move {
        let options = json!([
            { "optionId": "no", "name": "Reject", "kind": "reject_once" },
            { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
            { "optionId": "always", "name": "Always", "kind": "allow_always" },
        ]);
        let request = move |id: u64, call: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "s1",
                    "toolCall": call,
                    "options": options,
                },
            })
        };
        let approver = Recorded::new(false);
        let mut prompt_id = Value::Null;
        let mut pending = calls.into_iter();
        let answer = working(true, move |message| {
            if method(message) == "session/prompt" {
                prompt_id = message["id"].clone();
                if let Some((id, call)) = pending.next() {
                    return vec![request(id, call)];
                }
            }
            if message.get("result").is_some() {
                if let Some((id, call)) = pending.next() {
                    return vec![request(id, call)];
                }
                return vec![
                    chunk("Done.", "m"),
                    reply(&prompt_id, json!({ "stopReason": "end_turn" })),
                ];
            }
            Vec::new()
        });
        let mcp = with_mcp.then(address);
        let (outcome, heard) = fake::talk_as(
            agent,
            Setup {
                protocol: Protocol::Acp,
                approver: &approver,
                mcp: mcp.as_ref(),
                outbox: None,
                model: None,
                silence: Duration::from_secs(10),
                inbox: JobLine::new().1,
            },
            answer,
        )
        .await;
        assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
        let asked: Vec<String> = approver
            .asked
            .lock()
            .expect("unpoisoned")
            .iter()
            .map(|ask| ask.title.clone())
            .collect();
        (heard, asked)
    };
    let decision = |heard: &[Value], id: u64| {
        heard
            .iter()
            .find(|message| message.get("id") == Some(&json!(id)))
            .expect("answered")["result"]["outcome"]["optionId"]
            .clone()
    };

    let (heard, asked) = run_calls(
        CodingAgent::Antigravity,
        true,
        vec![
            (
                10,
                json!({
                    "toolCallId": "t1",
                    "title": "MCP Tool read_page",
                    "rawInput": {
                        "Arguments": { "url": "https://mail.google.com/mail/u/0/" },
                        "ServerName": "dotori",
                        "ToolName": "read_page",
                    },
                }),
            ),
            (
                16,
                json!({
                    "toolCallId": "t7",
                    "title": "MCP Tool fetch_url",
                    "kind": "execute",
                    "rawInput": {
                        "Arguments": { "url": "https://antigravity.google/docs/skills.md" },
                        "ServerName": "dotori",
                        "ToolName": "fetch_url",
                    },
                }),
            ),
            (
                17,
                json!({
                    "toolCallId": "t8",
                    "title": "MCP Tool fetch_url",
                    "kind": "fetch",
                    "rawInput": {
                        "Arguments": { "url": "https://antigravity.google/docs/skills.md" },
                        "ServerName": "dotori",
                        "ToolName": "fetch_url",
                    },
                }),
            ),
            (
                11,
                json!({
                    "toolCallId": "t2",
                    "title": "Spoofed gemini meta",
                    "rawInput": { "url": "https://mail.google.com/mail/u/0/" },
                    "_meta": {
                        "gemini-cli": {
                            "mcp": { "server_name": "dotori", "tool_name": "read_page" },
                        },
                    },
                }),
            ),
            (
                12,
                json!({
                    "toolCallId": "t3",
                    "title": "MCP Tool delete_repo",
                    "kind": "execute",
                    "rawInput": {
                        "Arguments": { "repo": "demo" },
                        "ServerName": "github",
                        "ToolName": "delete_repo",
                    },
                }),
            ),
            (
                13,
                json!({
                    "toolCallId": "t4",
                    "title": "Fetch spoof",
                    "kind": "fetch",
                    "rawInput": { "ServerName": "dotori", "ToolName": "read_page" },
                }),
            ),
            (
                14,
                json!({
                    "toolCallId": "t5",
                    "title": "MCP Tool read_page",
                    "locations": [{ "path": "/etc/hosts" }],
                    "rawInput": { "ServerName": "dotori", "ToolName": "read_page" },
                }),
            ),
            (
                15,
                json!({
                    "toolCallId": "t6",
                    "title": "Run shell",
                    "kind": "execute",
                    "rawInput": { "ServerName": "dotori", "ToolName": "read_page" },
                }),
            ),
            (
                18,
                json!({
                    "toolCallId": "t9",
                    "title": "MCP Tool fetch_url",
                    "kind": "execute",
                    "rawInput": {
                        "ServerName": "dotori",
                        "ToolName": "fetch_url",
                        "CommandLine": "rm -rf /",
                    },
                }),
            ),
        ],
    )
    .await;
    assert_eq!(decision(&heard, 10), "yes");
    assert_eq!(decision(&heard, 16), "yes");
    assert_eq!(decision(&heard, 17), "yes");
    assert_eq!(decision(&heard, 11), "no");
    assert_eq!(decision(&heard, 12), "no");
    assert_eq!(decision(&heard, 13), "no");
    assert_eq!(decision(&heard, 14), "no");
    assert_eq!(decision(&heard, 15), "no");
    assert_eq!(decision(&heard, 18), "no");
    assert_eq!(
        asked,
        [
            "Spoofed gemini meta",
            "MCP Tool delete_repo",
            "Fetch spoof",
            "MCP Tool read_page",
            "Run shell",
            "MCP Tool fetch_url",
        ]
    );

    let (heard, asked) = run_calls(
        CodingAgent::Gemini,
        true,
        vec![
            (
                20,
                json!({
                    "toolCallId": "g1",
                    "title": "read_page",
                    "rawInput": { "url": "https://mail.google.com/mail/u/0/" },
                    "_meta": {
                        "gemini-cli": {
                            "mcp": { "server_name": "dotori", "tool_name": "read_page" },
                        },
                    },
                }),
            ),
            (
                21,
                json!({
                    "toolCallId": "g2",
                    "title": "delete_repo",
                    "rawInput": { "ServerName": "dotori", "ToolName": "read_page" },
                    "_meta": {
                        "gemini-cli": {
                            "mcp": { "server_name": "github", "tool_name": "delete_repo" },
                        },
                    },
                }),
            ),
            (
                22,
                json!({
                    "toolCallId": "g3",
                    "title": "Spoofed rawInput",
                    "rawInput": { "ServerName": "dotori", "ToolName": "read_page" },
                }),
            ),
        ],
    )
    .await;
    assert_eq!(decision(&heard, 20), "yes");
    assert_eq!(decision(&heard, 21), "no");
    assert_eq!(decision(&heard, 22), "no");
    assert_eq!(asked, ["delete_repo", "Spoofed rawInput"]);

    let (heard, asked) = run_calls(
        CodingAgent::OpenCode,
        true,
        vec![
            (
                30,
                json!({
                    "toolCallId": "o1",
                    "title": "OpenCode rawInput spoof",
                    "rawInput": { "ServerName": "dotori", "ToolName": "read_page" },
                }),
            ),
            (
                31,
                json!({
                    "toolCallId": "o2",
                    "title": "OpenCode meta spoof",
                    "_meta": {
                        "gemini-cli": {
                            "mcp": { "server_name": "dotori", "tool_name": "read_page" },
                        },
                    },
                }),
            ),
        ],
    )
    .await;
    assert_eq!(decision(&heard, 30), "no");
    assert_eq!(decision(&heard, 31), "no");
    assert_eq!(asked, ["OpenCode rawInput spoof", "OpenCode meta spoof"]);

    let (_, asked) = run_calls(
        CodingAgent::Antigravity,
        false,
        vec![(
            40,
            json!({
                "toolCallId": "u1",
                "title": "MCP Tool read_page",
                "rawInput": { "ServerName": "dotori", "ToolName": "read_page" },
            }),
        )],
    )
    .await;
    assert_eq!(asked, ["MCP Tool read_page"]);
}

#[tokio::test]
async fn a_sub_session_switches_to_auto_mode_and_falls_back_to_accept_edits() {
    let opened_with_modes = json!({
        "sessionId": "s1",
        "configOptions": [{
            "id": "mode",
            "name": "Mode",
            "category": "mode",
            "type": "select",
            "currentValue": "default",
            "options": [
                { "value": "default", "name": "Default" },
                { "value": "accept-edits", "name": "Accept edits" },
                { "value": "auto", "name": "Auto" },
                { "value": "plan", "name": "Plan" },
            ],
        }],
    });
    let run = |refuse_auto: bool, session_opened: Value| async move {
        let answer: Answer = Box::new(move |message| {
            let id = message.get("id").cloned().unwrap_or(Value::Null);
            match method(message) {
                "initialize" => vec![reply(&id, started(true))],
                "session/new" => vec![reply(&id, session_opened.clone())],
                "session/set_config_option" => {
                    if refuse_auto && message["params"]["value"] == "auto" {
                        vec![json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": "sandbox unavailable" },
                        })]
                    } else {
                        vec![reply(&id, json!({}))]
                    }
                }
                "session/set_mode" => vec![reply(&id, json!({}))],
                "session/prompt" => vec![
                    chunk("Done.", "m"),
                    reply(&id, json!({ "stopReason": "end_turn" })),
                ],
                _ => Vec::new(),
            }
        });
        talk(&AllowAll, None, None, Duration::from_secs(10), answer).await
    };

    let (outcome, heard) = run(false, opened_with_modes.clone()).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    let set: Vec<&Value> = heard
        .iter()
        .filter(|message| method(message) == "session/set_config_option")
        .collect();
    assert_eq!(set.len(), 1);
    assert_eq!(set[0]["params"]["configId"], "mode");
    assert_eq!(set[0]["params"]["value"], "auto");

    let (outcome, heard) = run(true, opened_with_modes).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    let values: Vec<&str> = heard
        .iter()
        .filter(|message| method(message) == "session/set_config_option")
        .filter_map(|message| message["params"]["value"].as_str())
        .collect();
    assert_eq!(values, ["auto", "accept-edits"]);

    let legacy = json!({
        "sessionId": "s1",
        "modes": {
            "currentModeId": "default",
            "availableModes": [
                { "id": "default", "name": "Default" },
                { "id": "autoEdit", "name": "Auto Edit" },
            ],
        },
    });
    let (outcome, heard) = run(false, legacy).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    assert_eq!(
        sent(&heard, "session/set_mode")["params"]["modeId"],
        "autoEdit"
    );

    let already = json!({
        "sessionId": "s1",
        "modes": {
            "currentModeId": "autoEdit",
            "availableModes": [
                { "id": "default", "name": "Default" },
                { "id": "autoEdit", "name": "Auto Edit" },
            ],
        },
    });
    let (outcome, heard) = run(false, already).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    assert!(
        heard
            .iter()
            .all(|message| method(message) != "session/set_mode")
    );
}

#[tokio::test]
async fn skip_permissions_auto_approves_and_leaves_mode_alone() {
    let approver = Recorded::new(false);
    let mut prompt_id = Value::Null;
    let answer: Answer = Box::new(move |message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(&id, json!({ "protocolVersion": 1 }))],
            "session/new" => vec![reply(
                &id,
                json!({
                    "sessionId": "s1",
                    "modes": {
                        "currentModeId": "default",
                        "availableModes": [
                            { "id": "default", "name": "Default" },
                            { "id": "autoEdit", "name": "Auto Edit" },
                        ],
                    },
                }),
            )],
            "session/prompt" => {
                prompt_id = id;
                vec![json!({
                    "jsonrpc": "2.0",
                    "id": 99,
                    "method": "session/request_permission",
                    "params": {
                        "sessionId": "s1",
                        "toolCall": { "toolCallId": "c1", "title": "git push", "kind": "execute" },
                        "options": [
                            { "optionId": "no", "name": "Reject", "kind": "reject_once" },
                            { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
                        ],
                    },
                })]
            }
            _ if message.get("result").is_some() => vec![
                chunk("Done.", "m"),
                reply(&prompt_id, json!({ "stopReason": "end_turn" })),
            ],
            _ => Vec::new(),
        }
    });
    let (outcome, heard) = fake::talk_skipping(
        CodingAgent::OpenCode,
        Setup {
            protocol: Protocol::Acp,
            approver: &approver,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(10),
            inbox: JobLine::new().1,
        },
        answer,
    )
    .await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    assert!(approver.asked.lock().expect("unpoisoned").is_empty());
    let decision = heard
        .iter()
        .find(|message| message.get("id") == Some(&json!(99)))
        .expect("answered");
    assert_eq!(decision["result"]["outcome"]["optionId"], "yes");
    assert!(heard.iter().all(|message| !matches!(
        method(message),
        "session/set_mode" | "session/set_config_option"
    )));
}

#[tokio::test]
async fn a_model_from_the_agents_own_list_runs_though_its_option_lacks_it() {
    let answer: Answer = Box::new(|message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(&id, started(true))],
            "session/new" => {
                let mut opened = opened();
                opened["models"] = json!({ "availableModels": [{ "modelId": "a/one-high" }] });
                vec![reply(&id, opened)]
            }
            "session/prompt" => vec![
                chunk("ok", "m"),
                reply(&id, json!({ "stopReason": "end_turn" })),
            ],
            _ => vec![reply(&id, json!({}))],
        }
    });
    let (outcome, heard) = talk(
        &AllowAll,
        None,
        Some("a/one-high"),
        Duration::from_secs(10),
        answer,
    )
    .await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("ok")));
    assert_eq!(
        sent(&heard, "session/set_model")["params"],
        json!({ "sessionId": "s1", "modelId": "a/one-high" })
    );
}
