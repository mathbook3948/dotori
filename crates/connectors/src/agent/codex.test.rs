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

async fn talk(
    approver: &dyn Asker,
    mcp: Option<&McpAddress>,
    model: Option<&str>,
    silence: Duration,
    answer: Answer,
) -> (SubSessionOutcome, Vec<Value>) {
    let setup = Setup {
        protocol: Protocol::Codex,
        approver,
        mcp,
        outbox: None,
        model,
        silence,
        inbox: JobLine::new().1,
    };
    fake::talk(setup, answer).await
}

fn reply(id: &Value, result: Value) -> Value {
    json!({ "id": id, "result": result })
}

fn told(method: &str, params: Value) -> Value {
    json!({ "method": method, "params": params })
}

fn completed(item: Value) -> Value {
    told(
        "item/completed",
        json!({ "threadId": "t1", "turnId": "u1", "item": item, "completedAtMs": 0 }),
    )
}

fn said(text: &str, phase: &str) -> Value {
    completed(json!({ "type": "agentMessage", "id": text, "text": text, "phase": phase }))
}

fn ran(command: &str) -> Value {
    completed(json!({ "type": "commandExecution", "id": command, "command": command }))
}

fn ended(status: &str, error: Value) -> Value {
    told(
        "turn/completed",
        json!({ "threadId": "t1", "turn": { "id": "u1", "status": status, "error": error } }),
    )
}

fn asks(id: u64, method: &str, params: Value) -> Value {
    json!({ "id": id, "method": method, "params": params })
}

fn working(mut on_turn: impl FnMut(&Value) -> Vec<Value> + Send + 'static) -> Answer {
    Box::new(move |message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(&id, json!({ "userAgent": "codex" }))],
            "initialized" => Vec::new(),
            "thread/start" => vec![reply(&id, json!({ "thread": { "id": "t1" } }))],
            "turn/start" => {
                let mut said = vec![reply(
                    &id,
                    json!({ "turn": { "id": "u1", "status": "inProgress" } }),
                )];
                said.extend(on_turn(message));
                said
            }
            _ => on_turn(message),
        }
    })
}

#[tokio::test]
async fn a_thread_gives_its_final_answer_after_an_approved_command() {
    let approver = Recorded::new(true);
    let answer = working(|message| {
        if method(message) == "turn/start" {
            return vec![
                said("Let me look.", "commentary"),
                asks(
                    90,
                    "item/commandExecution/requestApproval",
                    json!({
                        "threadId": "t1",
                        "turnId": "u1",
                        "itemId": "c1",
                        "command": "rm old.txt",
                        "cwd": "/w",
                    }),
                ),
            ];
        }
        if message.get("id") == Some(&json!(90)) {
            return vec![
                ran("rm old.txt"),
                said("Tidied it.", "final_answer"),
                ended("completed", Value::Null),
            ];
        }
        Vec::new()
    });
    let mcp = address();
    let (outcome, heard) = talk(
        &approver,
        Some(&mcp),
        Some("gpt-5.5"),
        Duration::from_secs(60),
        answer,
    )
    .await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Tidied it."))
    );
    assert!(heard.iter().all(|message| message.get("jsonrpc").is_none()));
    assert!(sent(&heard, "initialized").get("params").is_none());
    let start = &sent(&heard, "thread/start")["params"];
    assert_eq!(start["model"], "gpt-5.5");
    assert_eq!(start["developerInstructions"], "Be a sub-session.");
    assert_eq!(start["sandbox"], "workspace-write");
    let dotori = &start["config"]["mcp_servers"]["dotori"];
    assert_eq!(dotori["url"], "http://127.0.0.1:4000/mcp");
    assert_eq!(dotori["bearer_token_env_var"], "DOTORI_MCP_TOKEN");
    assert!(!start.to_string().contains("secret"));
    let turn = &sent(&heard, "turn/start")["params"];
    assert_eq!(turn["threadId"], "t1");
    assert_eq!(turn["input"][0]["text"], "# Tidy\n\nTidy the folder.");
    let decision = heard
        .iter()
        .find(|message| message.get("id") == Some(&json!(90)))
        .expect("answered");
    assert_eq!(decision["result"]["decision"], "accept");
    let asked = approver.asked.lock().expect("unpoisoned");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].title, "rm old.txt");
    assert_eq!(asked[0].kind.as_deref(), Some("execute"));
    assert_eq!(asked[0].paths, ["/w"]);
}

#[tokio::test]
async fn refusals_decline_new_and_legacy_requests() {
    let approver = Recorded::new(false);
    let answer = working(|message| {
        if method(message) == "turn/start" {
            return vec![
                asks(
                    90,
                    "item/fileChange/requestApproval",
                    json!({ "threadId": "t1", "turnId": "u1", "itemId": "f1", "grantRoot": "/w" }),
                ),
                asks(
                    91,
                    "execCommandApproval",
                    json!({ "conversationId": "t1", "callId": "c", "command": ["ls", "-la", "my file"], "cwd": "/w" }),
                ),
            ];
        }
        if message.get("id") == Some(&json!(91)) {
            return vec![
                said("Could not.", "final_answer"),
                ended("completed", Value::Null),
            ];
        }
        Vec::new()
    });
    let (outcome, heard) = talk(&approver, None, None, Duration::from_secs(60), answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Could not."))
    );
    let answered = |id: u64| {
        heard
            .iter()
            .find(|message| message.get("id") == Some(&json!(id)))
            .map(|message| message["result"]["decision"].clone())
    };
    assert_eq!(answered(90), Some(json!("decline")));
    assert_eq!(
        answered(91),
        Some(json!({ "denied": { "rejection": "The owner declined." } }))
    );
    let asked = approver.asked.lock().expect("unpoisoned");
    assert_eq!(asked[1].title, "ls -la 'my file'");
    assert!(
        sent(&heard, "thread/start")["params"]
            .get("config")
            .is_none()
    );
}

#[tokio::test]
async fn a_widened_permission_grants_only_what_the_owner_allowed() {
    let approver = Recorded::new(true);
    let answer = working(|message| {
        if method(message) == "turn/start" {
            return vec![asks(
                90,
                "item/permissions/requestApproval",
                json!({
                    "threadId": "t1",
                    "turnId": "u1",
                    "itemId": "p1",
                    "cwd": "/w",
                    "reason": "Reach the network",
                    "permissions": { "network": { "enabled": true }, "fileSystem": null },
                }),
            )];
        }
        if message.get("id") == Some(&json!(90)) {
            return vec![
                said("Done.", "final_answer"),
                ended("completed", Value::Null),
            ];
        }
        Vec::new()
    });
    let (_, heard) = talk(&approver, None, None, Duration::from_secs(60), answer).await;
    let granted = heard
        .iter()
        .find(|message| message.get("id") == Some(&json!(90)))
        .expect("answered");
    assert_eq!(
        granted["result"],
        json!({ "permissions": { "network": { "enabled": true } }, "scope": "turn" })
    );
    let asked = approver.asked.lock().expect("unpoisoned");
    assert_eq!(asked[0].title, "Reach the network");
}

#[tokio::test]
async fn a_thread_silent_after_its_last_command_gives_no_answer() {
    let answer = working(|message| {
        if method(message) != "turn/start" {
            return Vec::new();
        }
        vec![
            said("I will fix the file now.", "commentary"),
            ran("sed -i s/a/b/ f"),
            ended("completed", Value::Null),
        ]
    });
    let (outcome, _) = talk(&AllowAll, None, None, Duration::from_secs(60), answer).await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("no final answer")),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn a_failed_turn_gives_its_error() {
    let answer = working(|message| {
        if method(message) != "turn/start" {
            return Vec::new();
        }
        vec![ended(
            "failed",
            json!({ "message": "Not signed in", "codexErrorInfo": null }),
        )]
    });
    let (outcome, _) = talk(&AllowAll, None, None, Duration::from_secs(60), answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Failed(String::from("codex failed: Not signed in"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_silent_thread_is_interrupted() {
    let answer = working(|message| {
        if method(message) == "turn/interrupt" {
            let id = message.get("id").cloned().unwrap_or(Value::Null);
            return vec![reply(&id, json!({})), ended("interrupted", Value::Null)];
        }
        Vec::new()
    });
    let (outcome, heard) = talk(&AllowAll, None, None, Duration::from_millis(200), answer).await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("got stuck")),
        "{outcome:?}"
    );
    let interrupt = &sent(&heard, "turn/interrupt")["params"];
    assert_eq!(interrupt, &json!({ "threadId": "t1", "turnId": "u1" }));
}

#[tokio::test]
async fn a_request_dotori_does_not_offer_is_refused() {
    let answer = working(|message| {
        if method(message) == "turn/start" {
            return vec![asks(
                90,
                "item/tool/requestUserInput",
                json!({ "threadId": "t1", "turnId": "u1", "itemId": "q1", "questions": [] }),
            )];
        }
        if message.get("id") == Some(&json!(90)) {
            return vec![
                said("Went on.", "final_answer"),
                ended("completed", Value::Null),
            ];
        }
        Vec::new()
    });
    let (outcome, heard) = talk(&AllowAll, None, None, Duration::from_secs(60), answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Went on."))
    );
    let refused = heard
        .iter()
        .find(|message| message.get("id") == Some(&json!(90)))
        .expect("answered");
    assert_eq!(refused["error"]["code"], -32601);
}

#[tokio::test]
async fn each_item_the_agent_starts_is_heard_as_a_step() {
    let approver = Recorded::new(true);
    let answer = working(|message| {
        if method(message) != "turn/start" {
            return Vec::new();
        }
        let started = |item: Value| {
            told(
                "item/started",
                json!({ "threadId": "t1", "turnId": "u1", "item": item }),
            )
        };
        vec![
            started(json!({ "type": "webSearch", "id": "w1", "query": "rust release" })),
            started(json!({ "type": "reasoning", "id": "r1" })),
            told(
                "item/started",
                json!({ "threadId": "other", "item": { "type": "commandExecution" } }),
            ),
            started(
                json!({ "type": "fileChange", "id": "f1", "changes": [{ "path": "/w/a.rs" }] }),
            ),
            said("Done.", "final_answer"),
            ended("completed", Value::Null),
        ]
    });
    let (outcome, _) = talk(&approver, None, None, Duration::from_secs(5), answer).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    assert_eq!(
        *approver.steps.lock().expect("unpoisoned"),
        vec![
            Step::Search(String::from("rust release")),
            Step::Change(String::from("a.rs"))
        ]
    );
}

#[tokio::test]
async fn resuming_a_thread_calls_thread_resume_with_the_saved_id() {
    let answer: Answer = Box::new(|message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => vec![reply(&id, json!({}))],
            "thread/resume" => vec![reply(&id, json!({ "thread": { "id": "thr-old" } }))],
            "turn/start" => vec![
                reply(
                    &id,
                    json!({ "turn": { "id": "u2", "status": "inProgress" } }),
                ),
                told(
                    "item/completed",
                    json!({
                        "threadId": "thr-old",
                        "turnId": "u2",
                        "item": { "type": "agentMessage", "id": "m2", "text": "Continued.", "phase": "final_answer" },
                    }),
                ),
                told(
                    "turn/completed",
                    json!({ "threadId": "thr-old", "turn": { "id": "u2", "status": "completed" } }),
                ),
            ],
            _ => Vec::new(),
        }
    });
    let (reply, heard) = fake::talk_reply(
        Setup {
            protocol: Protocol::Codex,
            approver: &AllowAll,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(5),
            inbox: JobLine::new().1,
        },
        Some("thr-old"),
        answer,
    )
    .await;
    assert_eq!(
        reply.outcome,
        SubSessionOutcome::Finished(String::from("Continued."))
    );
    assert_eq!(reply.session.as_deref(), Some("thr-old"));
    let resumed = heard
        .iter()
        .find(|message| method(message) == "thread/resume")
        .expect("thread/resume called");
    assert_eq!(resumed["params"]["threadId"], "thr-old");
    assert!(
        !heard
            .iter()
            .any(|message| method(message) == "thread/start")
    );
}

#[tokio::test]
async fn skip_permissions_starts_codex_without_approvals_or_sandbox() {
    let (outcome, heard) = fake::talk_skipping(
        super::super::CodingAgent::Codex,
        Setup {
            protocol: Protocol::Codex,
            approver: &AllowAll,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(5),
            inbox: JobLine::new().1,
        },
        working(|_| {
            vec![
                said("Done.", "final_answer"),
                ended("completed", Value::Null),
            ]
        }),
    )
    .await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    let started = sent(&heard, "thread/start");
    assert_eq!(started["params"]["approvalPolicy"], "never");
    assert_eq!(started["params"]["sandbox"], "danger-full-access");
}

async fn failed_with(
    limits: Option<Value>,
    info: Value,
) -> dotori_core::sub_session::SubSessionReply {
    let answer = working(move |message| {
        if method(message) != "turn/start" {
            return Vec::new();
        }
        let limits = limits.clone().map(|limits| {
            told(
                "account/rateLimits/updated",
                json!({ "rateLimits": limits }),
            )
        });
        let error = json!({ "message": "No usage left", "codexErrorInfo": info });
        limits.into_iter().chain([ended("failed", error)]).collect()
    });
    let setup = Setup {
        outbox: None,
        protocol: Protocol::Codex,
        approver: &AllowAll,
        mcp: None,
        model: None,
        silence: Duration::from_secs(5),
        inbox: JobLine::new().1,
    };
    fake::talk_reply(setup, None, answer).await.0
}

fn window(used: u64, resets: u64) -> Value {
    json!({ "usedPercent": used, "windowDurationMins": 300, "resetsAt": resets })
}

#[tokio::test]
async fn a_used_up_plan_ends_as_limited_until_its_last_full_window_resets() {
    let cases = [
        (
            Some(
                json!({ "primary": window(100, 1_700_000_600), "secondary": window(40, 1_700_900_000) }),
            ),
            Some(1_700_000_600_000),
        ),
        (
            Some(
                json!({ "primary": window(100, 1_700_000_600), "secondary": window(100, 1_700_900_000) }),
            ),
            Some(1_700_900_000_000),
        ),
        (Some(json!({ "primary": null, "secondary": null })), None),
        (None, None),
    ];
    for (limits, resets) in cases {
        let reply = failed_with(limits, json!("usageLimitExceeded")).await;
        assert_eq!(
            reply.outcome,
            SubSessionOutcome::Limited {
                why: String::from("codex failed: No usage left"),
                resets,
            }
        );
        assert_eq!(reply.session.as_deref(), Some("t1"));
    }
}

#[tokio::test]
async fn a_busy_server_is_no_usage_limit_even_with_a_full_window() {
    let full = json!({ "primary": window(100, 1_700_000_600), "secondary": null });
    for info in [
        Value::Null,
        json!("serverOverloaded"),
        json!({ "responseTooManyFailedAttempts": { "httpStatusCode": 429 } }),
    ] {
        let reply = failed_with(Some(full.clone()), info).await;
        assert_eq!(
            reply.outcome,
            SubSessionOutcome::Failed(String::from("codex failed: No usage left"))
        );
        assert_eq!(reply.session, None);
    }
}

#[tokio::test]
async fn a_spend_limit_tells_no_reset_even_with_a_full_window() {
    let full = json!({ "primary": window(100, 1_700_000_600), "secondary": null });
    let reply = failed_with(Some(full), json!("projectSpendLimitExceeded")).await;
    assert_eq!(
        reply.outcome,
        SubSessionOutcome::Limited {
            why: String::from("codex failed: No usage left"),
            resets: None,
        }
    );
}

#[test]
fn codex_gets_a_tools_pictures_beside_its_text() {
    let answer = tool_answer(Some(json!({ "result": { "isError": false, "content": [
        { "type": "text", "text": "Taken." },
        { "type": "image", "data": "AAAA", "mimeType": "image/png", "_meta": {} },
    ] } })));

    assert_eq!(
        answer,
        json!({ "success": true, "contentItems": [
            { "type": "inputText", "text": "Taken." },
            { "type": "inputImage", "imageUrl": "data:image/png;base64,AAAA" },
        ] })
    );
}
