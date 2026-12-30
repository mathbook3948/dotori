use std::time::Duration;

use dotori_core::sub_session::JobLine;
use dotori_core::sub_session::Step;
use dotori_core::sub_session::SubSessionOutcome;

use super::super::AllowAll;
use super::super::Asker;
use super::super::fake;
use super::super::fake::Answer;
use super::super::fake::Protocol;
use super::super::fake::Recorded;
use super::super::fake::Setup;
use super::*;

async fn talk(
    approver: &dyn Asker,
    silence: Duration,
    answer: Answer,
) -> (SubSessionOutcome, Vec<Value>) {
    let setup = Setup {
        protocol: Protocol::Claude,
        approver,
        mcp: None,
        outbox: None,
        model: None,
        silence,
        inbox: JobLine::new().1,
    };
    fake::talk(setup, answer).await
}

fn kind(message: &Value) -> &str {
    message.get("type").and_then(Value::as_str).unwrap_or("")
}

fn finished(text: &str) -> Value {
    json!({ "type": "result", "subtype": "success", "is_error": false, "result": text })
}

fn may_use(id: &str) -> Value {
    json!({
        "type": "control_request",
        "request_id": id,
        "request": {
            "subtype": "can_use_tool",
            "tool_name": "Bash",
            "display_name": "Bash",
            "input": { "command": "rm -f old.txt", "description": "Remove old file" },
            "description": "Remove old file",
            "blocked_path": "/w/old.txt",
            "tool_use_id": "toolu_1",
        },
    })
}

fn answered<'a>(heard: &'a [Value], id: &str) -> &'a Value {
    heard
        .iter()
        .find(|message| message["response"]["request_id"] == id)
        .unwrap_or_else(|| panic!("no answer to {id} in {heard:?}"))
}

fn asking(allow_reply: &'static str) -> Answer {
    Box::new(move |message| match kind(message) {
        "user" => vec![
            json!({ "type": "system", "subtype": "init", "session_id": "s" }),
            may_use("r1"),
        ],
        "control_response" => vec![finished(allow_reply)],
        _ => Vec::new(),
    })
}

#[tokio::test]
async fn a_turn_gives_its_result_after_an_approved_tool() {
    let approver = Recorded::new(true);
    let (outcome, heard) = talk(&approver, Duration::from_secs(60), asking("Tidied it.")).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Tidied it."))
    );
    let brief = heard
        .iter()
        .find(|message| kind(message) == "user")
        .expect("a brief");
    assert_eq!(
        brief["message"]["content"][0]["text"],
        "# Tidy\n\nTidy the folder."
    );
    let decision = &answered(&heard, "r1")["response"];
    assert_eq!(decision["subtype"], "success");
    assert_eq!(decision["response"]["behavior"], "allow");
    assert_eq!(
        decision["response"]["updatedInput"]["command"],
        "rm -f old.txt"
    );
    let asked = approver.asked.lock().expect("unpoisoned");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].title, "Remove old file");
    assert_eq!(asked[0].kind.as_deref(), Some("Bash"));
    assert_eq!(asked[0].paths, ["/w/old.txt"]);
}

#[tokio::test]
async fn a_refused_tool_is_denied() {
    let approver = Recorded::new(false);
    let (outcome, heard) = talk(&approver, Duration::from_secs(60), asking("Could not.")).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Could not."))
    );
    let decision = &answered(&heard, "r1")["response"]["response"];
    assert_eq!(decision["behavior"], "deny");
    assert_eq!(decision["message"], "The owner declined.");
}

#[tokio::test]
async fn an_error_result_fails_with_its_text() {
    let answer: Answer = Box::new(|message| match kind(message) {
        "user" => vec![json!({
            "type": "result",
            "subtype": "success",
            "is_error": true,
            "result": "Invalid API key",
        })],
        _ => Vec::new(),
    });
    let (outcome, _) = talk(&AllowAll, Duration::from_secs(60), answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Failed(String::from("claude failed: Invalid API key"))
    );
}

#[tokio::test]
async fn an_empty_result_gives_no_answer() {
    let answer: Answer = Box::new(|message| match kind(message) {
        "user" => vec![finished("  ")],
        _ => Vec::new(),
    });
    let (outcome, _) = talk(&AllowAll, Duration::from_secs(60), answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Failed(String::from("claude gave no final answer"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_silent_turn_is_interrupted() {
    let answer: Answer = Box::new(|message| {
        if message["request"]["subtype"] != "interrupt" {
            return Vec::new();
        }
        vec![
            json!({
                "type": "control_response",
                "response": { "subtype": "success", "request_id": message["request_id"] },
            }),
            json!({ "type": "result", "subtype": "error_during_execution", "is_error": true }),
        ]
    });
    let (outcome, heard) = talk(&AllowAll, Duration::from_millis(200), answer).await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(why) if why.contains("got stuck")),
        "{outcome:?}"
    );
    assert!(
        heard
            .iter()
            .any(|message| message["request"]["subtype"] == "interrupt")
    );
}

#[tokio::test]
async fn a_request_dotori_does_not_offer_is_refused() {
    let answer: Answer = Box::new(|message| match kind(message) {
        "user" => vec![json!({
            "type": "control_request",
            "request_id": "r9",
            "request": { "subtype": "elicitation", "message": "Pick one" },
        })],
        "control_response" => vec![finished("Went on.")],
        _ => Vec::new(),
    });
    let (outcome, heard) = talk(&AllowAll, Duration::from_secs(60), answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Went on."))
    );
    assert_eq!(answered(&heard, "r9")["response"]["subtype"], "error");
}

#[tokio::test]
async fn each_tool_the_agent_calls_is_heard_as_a_step() {
    let recorded = Recorded::new(true);
    let answer: Answer = Box::new(|message| {
        if kind(message) != "user" {
            return Vec::new();
        }
        vec![
            json!({
                "type": "assistant",
                "message": { "content": [
                    { "type": "text", "text": "Looking." },
                    { "type": "tool_use", "id": "t1", "name": "WebSearch", "input": { "query": "seoul weather" } },
                ] },
            }),
            json!({
                "type": "assistant",
                "message": { "content": [
                    { "type": "tool_use", "id": "t2", "name": "Bash", "input": { "command": "ls" } },
                ] },
            }),
            finished("Sunny."),
        ]
    });
    let (outcome, _) = talk(&recorded, Duration::from_secs(5), answer).await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Sunny.")));
    assert_eq!(
        *recorded.steps.lock().expect("unpoisoned"),
        vec![Step::Search(String::from("seoul weather")), Step::Run]
    );
}

#[tokio::test]
async fn a_finished_run_keeps_the_session_id_for_resuming() {
    let answer: Answer = Box::new(|message| {
        if kind(message) != "user" {
            return Vec::new();
        }
        vec![
            json!({ "type": "system", "subtype": "init", "session_id": "claude-s1" }),
            json!({
                "type": "result",
                "subtype": "success",
                "is_error": false,
                "session_id": "claude-s1",
                "result": "All set.",
            }),
        ]
    });
    let (reply, _) = fake::talk_reply(
        Setup {
            protocol: Protocol::Claude,
            approver: &AllowAll,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(5),
            inbox: JobLine::new().1,
        },
        None,
        answer,
    )
    .await;
    assert_eq!(
        reply.outcome,
        SubSessionOutcome::Finished(String::from("All set."))
    );
    assert_eq!(reply.session.as_deref(), Some("claude-s1"));
}

#[tokio::test]
async fn dotori_mcp_tools_are_allowed_without_asking_when_connected() {
    let ask = |id: &str, tool: &str| {
        json!({
            "type": "control_request",
            "request_id": id,
            "request": {
                "subtype": "can_use_tool",
                "tool_name": tool,
                "display_name": tool,
                "input": { "url": "https://example.com" },
                "description": tool,
            },
        })
    };
    let approver = Recorded::new(false);
    let mut pending = vec![
        ("r1", "mcp__dotori__read_page"),
        ("r2", "mcp__other__read_page"),
        ("r3", "Bash"),
    ]
    .into_iter();
    let answer: Answer = Box::new(move |message| match kind(message) {
        "user" | "control_response" => match pending.next() {
            Some((id, tool)) => vec![ask(id, tool)],
            None => vec![finished("Done.")],
        },
        _ => Vec::new(),
    });
    let mcp = fake::address();
    let (outcome, heard) = fake::talk(
        Setup {
            protocol: Protocol::Claude,
            approver: &approver,
            mcp: Some(&mcp),
            outbox: None,
            model: None,
            silence: Duration::from_secs(60),
            inbox: JobLine::new().1,
        },
        answer,
    )
    .await;
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("Done.")));
    assert_eq!(
        answered(&heard, "r1")["response"]["response"]["behavior"],
        "allow"
    );
    assert_eq!(
        answered(&heard, "r2")["response"]["response"]["behavior"],
        "deny"
    );
    assert_eq!(
        answered(&heard, "r3")["response"]["response"]["behavior"],
        "deny"
    );
    let asked: Vec<String> = approver
        .asked
        .lock()
        .expect("unpoisoned")
        .iter()
        .filter_map(|item| item.kind.clone())
        .collect();
    assert_eq!(asked, ["mcp__other__read_page", "Bash"]);

    let unconnected = Recorded::new(false);
    let answer: Answer = Box::new(move |message| match kind(message) {
        "user" => vec![ask("r1", "mcp__dotori__read_page")],
        "control_response" => vec![finished("Blocked.")],
        _ => Vec::new(),
    });
    let (outcome, heard) = talk(&unconnected, Duration::from_secs(60), answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Blocked."))
    );
    assert_eq!(
        answered(&heard, "r1")["response"]["response"]["behavior"],
        "deny"
    );
    assert_eq!(unconnected.asked.lock().expect("unpoisoned").len(), 1);
}

#[tokio::test]
async fn skip_permissions_allows_claude_tools_without_asking() {
    let approver = Recorded::new(false);
    let answer: Answer = Box::new(|message| match kind(message) {
        "user" => vec![json!({
            "type": "control_request",
            "request_id": "r-skip",
            "request": {
                "subtype": "can_use_tool",
                "tool_name": "Bash",
                "display_name": "Bash",
                "input": { "command": "git push" },
                "description": "git push",
            },
        })],
        "control_response" => vec![finished("Done.")],
        _ => Vec::new(),
    });
    let (outcome, heard) = fake::talk_skipping(
        super::super::CodingAgent::ClaudeCode,
        Setup {
            protocol: Protocol::Claude,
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
    assert_eq!(
        answered(&heard, "r-skip")["response"]["response"]["behavior"],
        "allow"
    );
}

fn queue(message: &Value, state: &str) -> Value {
    json!({ "type": "command_lifecycle", "command_uuid": message["uuid"], "state": state })
}

async fn told_at_the_end(
    mut on_words: impl FnMut(&Value) -> Vec<Value> + Send + 'static,
) -> SubSessionOutcome {
    let (line, inbox) = JobLine::new();
    let setup = Setup {
        protocol: Protocol::Claude,
        approver: &AllowAll,
        mcp: None,
        outbox: None,
        model: None,
        silence: Duration::from_secs(60),
        inbox,
    };
    let mut prompted = false;
    let answer: Answer = Box::new(move |message| {
        if kind(message) != "user" {
            return Vec::new();
        }
        if std::mem::replace(&mut prompted, true) {
            return on_words(message);
        }
        vec![queue(message, "started")]
    });
    let went = line.tell(String::from("Leave a.txt.")).expect("listens");
    let (outcome, _) = fake::talk(setup, answer).await;
    assert_eq!(went.await, Ok(Ok(Told::Now)));
    outcome
}

#[tokio::test]
async fn words_that_came_as_claude_gave_its_result_get_their_own_turn() {
    let outcome = told_at_the_end(|words| {
        vec![
            finished("Tidied it all."),
            queue(words, "queued"),
            queue(words, "started"),
            finished("Tidied it, but left a.txt."),
        ]
    })
    .await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Tidied it, but left a.txt."))
    );
}

#[tokio::test]
async fn words_read_within_the_turn_leave_its_result_the_last_one() {
    let outcome = told_at_the_end(|words| {
        vec![
            queue(words, "queued"),
            queue(words, "started"),
            queue(words, "completed"),
            finished("Tidied it, but left a.txt."),
        ]
    })
    .await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Tidied it, but left a.txt."))
    );
}

#[tokio::test]
async fn words_claude_never_says_it_took_are_not_told() {
    let (line, inbox) = JobLine::new();
    let setup = Setup {
        protocol: Protocol::Claude,
        approver: &AllowAll,
        mcp: None,
        outbox: None,
        model: None,
        silence: Duration::from_secs(60),
        inbox,
    };
    let mut prompted = false;
    let answer: Answer = Box::new(move |message| {
        if kind(message) == "user" && std::mem::replace(&mut prompted, true) {
            return vec![finished("Tidied it all.")];
        }
        Vec::new()
    });
    let went = line.tell(String::from("Leave a.txt.")).expect("listens");
    let (outcome, _) = fake::talk(setup, answer).await;
    assert_eq!(
        outcome,
        SubSessionOutcome::Finished(String::from("Tidied it all."))
    );
    assert!(went.await.is_err());
}
