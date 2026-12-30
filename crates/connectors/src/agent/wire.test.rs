use dotori_core::BoxFuture;
use dotori_core::sub_session::JobLine;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionReply;

use super::super::AllowAll;
use super::super::Asker;
use super::super::PermissionAsk;
use super::super::fake;
use super::super::fake::Answer;
use super::super::fake::LEAVES;
use super::super::fake::Setup;
use super::super::fake::method;
use super::super::fake::pause;
use super::*;

const PROTOCOLS: [Protocol; 4] = [
    Protocol::Acp,
    Protocol::Claude,
    Protocol::Codex,
    Protocol::Pi,
];
const SILENCE: u64 = 30;
#[derive(Clone, Copy)]
enum Act {
    Pause(u64),
    Writes,
    StartsTool,
    EndsTool,
    Asks,
    Finishes,
}

fn acted(protocol: Protocol, act: Act, prompt: &Value) -> Vec<Value> {
    let update = |update: Value| json!({ "method": "session/update", "params": { "sessionId": "s", "update": update } });
    let item = |method: &str, item: Value| json!({ "method": method, "params": { "threadId": "s", "item": item } });
    match (protocol, act) {
        (_, Act::Pause(minutes)) => vec![pause(minutes)],
        (Protocol::Acp, Act::Writes) => vec![update(json!({
            "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "Hm" },
        }))],
        (Protocol::Acp, Act::StartsTool) => vec![
            update(json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "status": "pending" })),
            update(json!({
                "sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "in_progress",
            })),
        ],
        (Protocol::Acp, Act::EndsTool) => vec![
            update(json!({
                "sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "completed",
            })),
            update(
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "title": "ls" }),
            ),
        ],
        (Protocol::Acp, Act::Asks) => vec![json!({
            "id": 90,
            "method": "session/request_permission",
            "params": { "options": [{ "optionId": "yes", "kind": "allow_once" }] },
        })],
        (Protocol::Acp, Act::Finishes) => vec![
            update(json!({
                "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Done." },
            })),
            json!({ "id": prompt["id"], "result": { "stopReason": "end_turn" } }),
        ],
        (Protocol::Claude, Act::Writes) => {
            vec![json!({ "type": "stream_event", "session_id": "s", "event": {} })]
        }
        (Protocol::Claude, Act::StartsTool) => vec![json!({
            "type": "assistant",
            "message": { "content": [{ "type": "tool_use", "id": "c", "name": "Bash" }] },
        })],
        (Protocol::Claude, Act::EndsTool) => vec![json!({
            "type": "user",
            "message": { "content": [{ "type": "tool_result", "tool_use_id": "c" }] },
        })],
        (Protocol::Claude, Act::Asks) => vec![json!({
            "type": "control_request",
            "request_id": "ask",
            "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": {} },
        })],
        (Protocol::Claude, Act::Finishes) => vec![json!({
            "type": "result", "subtype": "success", "session_id": "s", "result": "Done.",
        })],
        (Protocol::Codex, Act::Writes) => vec![json!({
            "method": "item/reasoning/textDelta", "params": { "threadId": "s", "delta": "Hm" },
        })],
        (Protocol::Codex, Act::StartsTool) => vec![item(
            "item/started",
            json!({ "type": "commandExecution", "id": "c" }),
        )],
        (Protocol::Codex, Act::EndsTool) => vec![item(
            "item/completed",
            json!({ "type": "commandExecution", "id": "c" }),
        )],
        (Protocol::Codex, Act::Asks) => vec![json!({
            "id": 90, "method": "item/commandExecution/requestApproval", "params": { "command": "ls" },
        })],
        (Protocol::Codex, Act::Finishes) => vec![
            item(
                "item/completed",
                json!({ "type": "agentMessage", "id": "m", "text": "Done.", "phase": "final_answer" }),
            ),
            json!({
                "method": "turn/completed",
                "params": { "threadId": "s", "turn": { "id": "u", "status": "completed" } },
            }),
        ],
        (Protocol::Pi, Act::Writes) => vec![json!({ "type": "message_update" })],
        (Protocol::Pi, Act::StartsTool) => {
            vec![json!({ "type": "tool_execution_start", "toolCallId": "c", "toolName": "bash" })]
        }
        (Protocol::Pi, Act::EndsTool) => {
            vec![json!({ "type": "tool_execution_end", "toolCallId": "c", "toolName": "bash" })]
        }
        (Protocol::Pi, Act::Asks) => {
            vec![json!({ "type": "extension_ui_request", "id": "ask", "method": "confirm" })]
        }
        (Protocol::Pi, Act::Finishes) => vec![
            json!({
                "type": "message_end",
                "message": { "role": "assistant", "content": [{ "type": "text", "text": "Done." }] },
            }),
            json!({ "type": "agent_settled", "aborted": false }),
        ],
    }
}

fn opened(protocol: Protocol, message: &Value) -> Option<Vec<Value>> {
    let result = match (protocol, method(message)) {
        (Protocol::Acp, "initialize") => {
            json!({ "protocolVersion": 1, "agentCapabilities": { "loadSession": true } })
        }
        (Protocol::Acp, "session/new") => json!({ "sessionId": "s" }),
        (Protocol::Codex, "initialize") => json!({}),
        (Protocol::Codex, "thread/start") => json!({ "thread": { "id": "s" } }),
        _ => return None,
    };
    Some(vec![json!({ "id": message["id"], "result": result })])
}

fn is_prompt(message: &Value) -> bool {
    matches!(method(message), "session/prompt" | "turn/start")
        || matches!(message["type"].as_str(), Some("user" | "prompt"))
}

fn is_answer(message: &Value) -> bool {
    message["id"] == 90
        || matches!(
            message["type"].as_str(),
            Some("control_response" | "extension_ui_response")
        )
}

async fn turn(protocol: Protocol, asker: &dyn Asker, acts: Vec<Act>) -> SubSessionReply {
    let mut acts = acts.into_iter();
    let mut prompt = Value::Null;
    let answer: Answer = Box::new(move |message| {
        if let Some(opened) = opened(protocol, message) {
            return opened;
        }
        let mut said = Vec::new();
        if is_prompt(message) {
            prompt = message.clone();
            if protocol == Protocol::Codex {
                said.push(json!({ "id": message["id"], "result": { "turn": { "id": "u" } } }));
            }
        } else if !is_answer(message) {
            return Vec::new();
        }
        for act in acts.by_ref() {
            said.extend(acted(protocol, act, &prompt));
            if matches!(act, Act::Asks) {
                break;
            }
        }
        said
    });
    let setup = Setup {
        protocol,
        approver: asker,
        mcp: None,
        outbox: None,
        model: None,
        silence: Duration::from_secs(SILENCE * 60),
        inbox: JobLine::new().1,
    };
    fake::talk_reply(setup, None, answer).await.0
}

fn assert_done(protocol: Protocol, reply: &SubSessionReply) {
    assert_eq!(
        reply.outcome,
        SubSessionOutcome::Finished(String::from("Done.")),
        "{protocol:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn an_agent_at_work_runs_for_as_long_as_it_takes() {
    for protocol in PROTOCOLS {
        let mut acts = Vec::new();
        for _ in 0..40 {
            acts.extend([Act::Pause(SILENCE - 1), Act::Writes]);
        }
        acts.push(Act::Finishes);
        assert_done(protocol, &turn(protocol, &AllowAll, acts).await);
    }
}

#[tokio::test(start_paused = true)]
async fn a_tool_that_says_nothing_for_hours_is_not_stuck() {
    for protocol in PROTOCOLS {
        let acts = vec![
            Act::StartsTool,
            Act::Pause(5 * 60),
            Act::EndsTool,
            Act::Finishes,
        ];
        assert_done(protocol, &turn(protocol, &AllowAll, acts).await);
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_silent_after_its_tool_ended_is_stuck_and_can_be_resumed() {
    for protocol in PROTOCOLS {
        let began = Instant::now();
        let acts = vec![
            Act::Writes,
            Act::StartsTool,
            Act::EndsTool,
            Act::Pause(5 * 60),
            Act::Finishes,
        ];
        let reply = turn(protocol, &AllowAll, acts).await;
        assert!(
            matches!(&reply.outcome, SubSessionOutcome::Failed(why) if why.contains("got stuck: it said nothing for 30 minutes")),
            "{protocol:?}: {reply:?}"
        );
        let resumes = (protocol != Protocol::Pi).then_some("s");
        assert_eq!(reply.session.as_deref(), resumes, "{protocol:?}");
        let took = began.elapsed();
        assert!(
            took < Duration::from_secs((SILENCE + 1) * 60),
            "{protocol:?} was ended after {took:?}"
        );
    }
}

struct Slow;

impl Asker for Slow {
    fn allow(&self, _ask: PermissionAsk) -> BoxFuture<'_, bool> {
        Box::pin(async {
            time::sleep(Duration::from_secs(9 * 60 * 60)).await;
            true
        })
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_waits_for_the_owner_is_not_stuck() {
    for protocol in PROTOCOLS {
        let acts = vec![Act::Asks, Act::Finishes];
        assert_done(protocol, &turn(protocol, &Slow, acts).await);
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_ends_while_the_owner_is_asked_ends_the_wait() {
    for protocol in [Protocol::Acp, Protocol::Claude, Protocol::Codex] {
        let began = Instant::now();
        let ends: Answer = {
            Box::new(move |message| {
                if let Some(opened) = opened(protocol, message) {
                    return opened;
                }
                if !is_prompt(message) {
                    return Vec::new();
                }
                let mut said = acted(protocol, Act::Asks, message);
                said.extend(acted(protocol, Act::Writes, message));
                said.extend([pause(1), LEAVES]);
                said
            })
        };
        let setup = Setup {
            protocol,
            approver: &Slow,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(SILENCE * 60),
            inbox: JobLine::new().1,
        };
        let (reply, _) = fake::talk_reply(setup, None, ends).await;
        assert!(
            matches!(&reply.outcome, SubSessionOutcome::Failed(why) if why.contains("ended before it answered")),
            "{protocol:?}: {reply:?}"
        );
        assert!(
            began.elapsed() < Duration::from_secs(5 * 60),
            "{protocol:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_silent_after_its_tool_was_refused_is_stuck() {
    let mut prompted = false;
    let answer: Answer = Box::new(move |message| {
        if let Some(opened) = opened(Protocol::Acp, message) {
            return opened;
        }
        if !is_prompt(message) || std::mem::replace(&mut prompted, true) {
            return Vec::new();
        }
        let mut said = acted(Protocol::Acp, Act::StartsTool, message);
        said.push(json!({
            "id": 90,
            "method": "session/request_permission",
            "params": {
                "toolCall": { "toolCallId": "c" },
                "options": [{ "optionId": "no", "kind": "reject_once" }],
            },
        }));
        said
    });
    let refuses = fake::Recorded::new(false);
    let setup = Setup {
        protocol: Protocol::Acp,
        approver: &refuses,
        mcp: None,
        outbox: None,
        model: None,
        silence: Duration::from_secs(SILENCE * 60),
        inbox: JobLine::new().1,
    };
    let reply = time::timeout(
        Duration::from_secs(60 * 60),
        fake::talk_reply(setup, None, answer),
    )
    .await
    .expect("ended as stuck")
    .0;
    assert!(
        matches!(&reply.outcome, SubSessionOutcome::Failed(why) if why.contains("got stuck")),
        "{reply:?}"
    );
}

fn told(message: &Value) -> Option<&str> {
    let text = match (method(message), message["type"].as_str()) {
        ("turn/steer", _) => &message["params"]["input"][0]["text"],
        (_, Some("steer")) => &message["message"],
        (_, Some("user")) => &message["message"]["content"][0]["text"],
        _ => return None,
    };
    text.as_str()
        .filter(|text| text.contains("The main session says this"))
}

fn takes(protocol: Protocol, message: &Value, took: bool) -> Vec<Value> {
    match protocol {
        Protocol::Codex if took => {
            vec![json!({ "id": message["id"], "result": { "turnId": "u" } })]
        }
        Protocol::Codex => vec![json!({
            "id": message["id"],
            "error": { "code": -32600, "message": "no active turn to steer" },
        })],
        Protocol::Pi => vec![json!({
            "id": message["id"], "type": "response", "command": "steer", "success": took,
        })],
        Protocol::Claude => ["queued", "started"]
            .map(|state| {
                json!({
                    "type": "command_lifecycle", "command_uuid": message["uuid"], "state": state,
                })
            })
            .to_vec(),
        Protocol::Acp => Vec::new(),
    }
}

fn reached<'a>(protocol: Protocol, asker: &'a dyn Asker) -> (JobLine, Setup<'a>) {
    let (line, inbox) = JobLine::new();
    let setup = Setup {
        protocol,
        approver: asker,
        mcp: None,
        outbox: None,
        model: None,
        silence: Duration::from_secs(SILENCE * 60),
        inbox,
    };
    (line, setup)
}

const STEERED: [Protocol; 3] = [Protocol::Claude, Protocol::Codex, Protocol::Pi];

#[tokio::test(start_paused = true)]
async fn words_said_while_a_tool_runs_reach_the_agent_in_order_and_its_turn_goes_on() {
    for protocol in STEERED {
        let (line, setup) = reached(protocol, &AllowAll);
        let mut prompt = Value::Null;
        let mut heard = 0;
        let answer: Answer = Box::new(move |message| {
            if let Some(opened) = opened(protocol, message) {
                return opened;
            }
            if told(message).is_some() {
                heard += 1;
                let mut said = takes(protocol, message, true);
                if heard == 2 {
                    said.extend(acted(protocol, Act::EndsTool, &prompt));
                    said.extend(acted(protocol, Act::Finishes, &prompt));
                }
                return said;
            }
            if !is_prompt(message) {
                return Vec::new();
            }
            prompt = message.clone();
            let mut said = Vec::new();
            if protocol == Protocol::Codex {
                said.push(json!({ "id": message["id"], "result": { "turn": { "id": "u" } } }));
            }
            if protocol == Protocol::Pi {
                said.push(json!({ "id": message["id"], "type": "response", "success": true }));
            }
            said.extend(acted(protocol, Act::StartsTool, message));
            said
        });
        let first = line.tell(String::from("Leave a.txt.")).expect("listens");
        let second = line.tell(String::from("Skip b.txt.")).expect("listens");
        let (reply, sent) = fake::talk_reply(setup, None, answer).await;

        assert_done(protocol, &reply);
        assert_eq!(first.await, Ok(Ok(Told::Now)), "{protocol:?}");
        assert_eq!(second.await, Ok(Ok(Told::Now)), "{protocol:?}");
        let words: Vec<&str> = sent.iter().filter_map(told).collect();
        assert_eq!(words.len(), 2, "{protocol:?}: {sent:?}");
        assert!(words[0].contains("Leave a.txt."), "{protocol:?}");
        assert!(words[1].contains("Skip b.txt."), "{protocol:?}");
        assert_eq!(
            line.tell(String::from("Too late.")).err(),
            Some(Untold::Ended),
            "{protocol:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn words_the_agent_turns_down_are_not_told() {
    for protocol in [Protocol::Codex, Protocol::Pi] {
        let (line, setup) = reached(protocol, &AllowAll);
        let mut prompt = Value::Null;
        let answer: Answer = Box::new(move |message| {
            if let Some(opened) = opened(protocol, message) {
                return opened;
            }
            if told(message).is_some() {
                let mut said = takes(protocol, message, false);
                said.extend(acted(protocol, Act::Finishes, &prompt));
                return said;
            }
            prompt = message.clone();
            match protocol {
                Protocol::Codex if is_prompt(message) => {
                    vec![json!({ "id": message["id"], "result": { "turn": { "id": "u" } } })]
                }
                Protocol::Pi => {
                    vec![json!({ "id": message["id"], "type": "response", "success": true })]
                }
                _ => Vec::new(),
            }
        });
        let went = line.tell(String::from("Leave a.txt.")).expect("listens");
        let (reply, _) = fake::talk_reply(setup, None, answer).await;

        assert_done(protocol, &reply);
        assert_eq!(went.await, Ok(Err(Untold::Refused)), "{protocol:?}");
    }
}

type Went = tokio::sync::oneshot::Receiver<Result<Told, Untold>>;

struct Talking {
    line: JobLine,
    went: std::sync::Mutex<Option<Went>>,
}

impl Asker for Talking {
    fn allow(&self, _ask: PermissionAsk) -> BoxFuture<'_, bool> {
        Box::pin(async {
            let went = self.line.tell(String::from("Leave a.txt."));
            *self.went.lock().expect("unpoisoned") = went.ok();
            time::sleep(Duration::from_secs(60)).await;
            true
        })
    }
}

#[tokio::test(start_paused = true)]
async fn words_said_while_the_owner_is_asked_go_to_the_agent_after_the_answer() {
    for protocol in [Protocol::Acp, Protocol::Claude, Protocol::Codex] {
        let (line, inbox) = JobLine::new();
        let asker = Talking {
            line,
            went: std::sync::Mutex::new(None),
        };
        let setup = Setup {
            protocol,
            approver: &asker,
            mcp: None,
            outbox: None,
            model: None,
            silence: Duration::from_secs(SILENCE * 60),
            inbox,
        };
        let mut prompt = Value::Null;
        let answer: Answer = Box::new(move |message| {
            if let Some(opened) = opened(protocol, message) {
                return opened;
            }
            if told(message).is_some() {
                let mut said = takes(protocol, message, true);
                said.extend(acted(protocol, Act::Finishes, &prompt));
                return said;
            }
            if is_answer(message) && protocol == Protocol::Acp {
                return acted(protocol, Act::Finishes, &prompt);
            }
            if !is_prompt(message) {
                return Vec::new();
            }
            prompt = message.clone();
            let mut said = Vec::new();
            if protocol == Protocol::Codex {
                said.push(json!({ "id": message["id"], "result": { "turn": { "id": "u" } } }));
            }
            said.extend(acted(protocol, Act::Asks, message));
            said
        });
        let (reply, sent) = fake::talk_reply(setup, None, answer).await;

        assert_done(protocol, &reply);
        let went = asker.went.lock().expect("unpoisoned").take();
        let went = went.expect("said").await;
        if protocol == Protocol::Acp {
            assert_eq!(went, Ok(Err(Untold::Cannot)));
            continue;
        }
        assert_eq!(went, Ok(Ok(Told::AfterAnswer)), "{protocol:?}");
        let answered = sent.iter().position(is_answer).expect("answered");
        let words = sent
            .iter()
            .position(|message| told(message).is_some())
            .expect("told");
        assert!(answered < words, "{protocol:?}: {sent:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn words_whose_sayer_stopped_waiting_never_reach_the_agent() {
    let (line, setup) = reached(Protocol::Codex, &AllowAll);
    let answer: Answer = Box::new(move |message| {
        if let Some(opened) = opened(Protocol::Codex, message) {
            return opened;
        }
        if !is_prompt(message) {
            return Vec::new();
        }
        let mut said = vec![json!({ "id": message["id"], "result": { "turn": { "id": "u" } } })];
        said.extend(acted(Protocol::Codex, Act::Finishes, message));
        said
    });
    drop(line.tell(String::from("Leave a.txt.")));
    let (reply, sent) = fake::talk_reply(setup, None, answer).await;

    assert_done(Protocol::Codex, &reply);
    assert!(
        sent.iter().all(|message| told(message).is_none()),
        "{sent:?}"
    );
}
