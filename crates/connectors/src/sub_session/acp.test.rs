use std::sync::Arc;
use std::sync::Mutex;

use super::super::AllowAll;
use dotori_core::BoxFuture;
use dotori_secret::Secret;
use tokio::io::BufReader;

use super::*;

struct Recorded {
    allow: bool,
    asked: Mutex<Vec<PermissionAsk>>,
}

impl Approver for Recorded {
    fn approve(&self, _spec: &SubSessionSpec, ask: PermissionAsk) -> BoxFuture<'_, bool> {
        self.asked.lock().expect("unpoisoned").push(ask);
        let allow = self.allow;
        Box::pin(async move { allow })
    }
}

fn spec() -> SubSessionSpec {
    SubSessionSpec {
        title: String::from("Tidy"),
        brief: String::from("Tidy the folder."),
        folder: None,
        provider: None,
        pc: None,
    }
}

fn address() -> McpAddress {
    McpAddress {
        url: String::from("http://127.0.0.1:4000/mcp"),
        token: Secret::new(String::from("secret")),
    }
}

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

type Answer = Box<dyn FnMut(&Value) -> Vec<Value> + Send>;

async fn talk(
    approver: &dyn Approver,
    mcp: Option<&McpAddress>,
    model: Option<&str>,
    limit: Duration,
    mut answer: Answer,
) -> (SubSessionOutcome, Vec<Value>) {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let (ours_read, ours_write) = tokio::io::split(ours);
    let (theirs_read, mut theirs_write) = tokio::io::split(theirs);
    let heard = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&heard);
    let agent = tokio::spawn(async move {
        let mut lines = BufReader::new(theirs_read).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).expect("json");
            kept.lock().expect("unpoisoned").push(message.clone());
            for said in answer(&message) {
                let mut line = said.to_string();
                line.push('\n');
                if theirs_write.write_all(line.as_bytes()).await.is_err() {
                    return;
                }
            }
        }
    });
    let spec = spec();
    let folder = std::env::temp_dir();
    let outcome = run(
        BufReader::new(ours_read),
        ours_write,
        Job {
            agent: "fake",
            spec: &spec,
            folder: &folder,
            mcp,
            model,
            system: "Be a sub-session.",
            approver,
            limit,
        },
    )
    .await;
    agent.abort();
    let heard = heard.lock().expect("unpoisoned").clone();
    (outcome, heard)
}

fn method(message: &Value) -> &str {
    message.get("method").and_then(Value::as_str).unwrap_or("")
}

fn sent<'a>(heard: &'a [Value], name: &str) -> &'a Value {
    heard
        .iter()
        .find(|message| method(message) == name)
        .unwrap_or_else(|| panic!("no {name} in {heard:?}"))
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
    let approver = Recorded {
        allow: true,
        asked: Mutex::new(Vec::new()),
    };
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
    let approver = Recorded {
        allow: false,
        asked: Mutex::new(Vec::new()),
    };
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
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("has no model c/three")),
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
async fn a_session_past_its_limit_is_cancelled() {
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
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("did not finish")),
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
