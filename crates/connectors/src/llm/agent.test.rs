use std::sync::Mutex;

use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::message::Content;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;

use super::*;
use crate::llm::transcript::Outcome;
use crate::llm::transcript::Said;

type Answer = Box<dyn FnMut(&Value) -> Vec<Value> + Send>;

fn fake(protocol: Protocol, mut answer: Answer) -> (Live, Arc<Mutex<Vec<Value>>>) {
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
    let (said, events) = mpsc::unbounded_channel();
    let tools = reply::tools(&[]);
    let bridges = tools
        .iter()
        .map(|spec| Bridge::tool(spec, said.clone()))
        .collect::<Result<Vec<_>, _>>()
        .expect("valid schemas");
    let agent_kind = match protocol {
        Protocol::Claude => CodingAgent::ClaudeCode,
        Protocol::Codex => CodingAgent::Codex,
        Protocol::Acp => CodingAgent::Gemini,
        Protocol::Pi => CodingAgent::Pi,
    };
    let opened = Opened {
        files: None,
        agent: agent_kind,
        protocol,
        folder: std::env::temp_dir(),
        model: None,
        system: String::from("Be dotori."),
        server: Arc::new(Server::new(Secret::new(String::from("t")), bridges)),
    };
    let live = Live::over(
        Setup::of("Be dotori.", &tools),
        opened,
        BufReader::new(ours_read),
        ours_write,
        None,
        said,
        events,
        vec![Aborted(agent)],
    );
    (live, heard)
}

fn say_call() -> Value {
    json!({ "thread": 1, "text": "Hello.", "done": true })
}

fn said_hello(reply: &ModelReply) -> String {
    let [Action::Say { content, .. }] = reply.actions.as_slice() else {
        panic!("not one say: {reply:?}");
    };
    assert_eq!(content.as_str(), "Hello.");
    let trace: Trace = serde_json::from_str(&reply.trace.as_ref().expect("a trace").data)
        .expect("a trace of ours");
    trace.ids[0].clone()
}

fn made_picture(folder: &std::path::Path) -> Arc<Picture> {
    let path = folder.join("made.png");
    image::DynamicImage::new_rgb8(2, 2)
        .save(&path)
        .expect("a picture");
    Arc::new(dotori_mcp::picture::read(&path).expect("read"))
}

#[tokio::test]
async fn claude_code_calls_dotoris_tools_over_its_own_channel() {
    let folder = tempfile::tempdir().expect("a folder");
    let (mut live, heard) = fake(
        Protocol::Claude,
        Box::new(|message| match message["type"].as_str() {
            Some("user") => vec![json!({
                "type": "control_request",
                "request_id": "m1",
                "request": {
                    "subtype": "mcp_message",
                    "server_name": "dotori",
                    "message": {
                        "jsonrpc": "2.0",
                        "id": 4,
                        "method": "tools/call",
                        "params": { "name": "say", "arguments": say_call() },
                    },
                },
            })],
            Some("control_response") => vec![json!({
                "type": "result",
                "subtype": "success",
                "is_error": false,
                "result": "",
            })],
            _ => Vec::new(),
        }),
    );
    live.take(Step::Prompt(vec![Piece::Text(String::from("Hi."))]));
    let reply = live.next().await.expect("a call");
    let id = said_hello(&reply);
    live.take(Step::Answer {
        results: vec![(id, Ok(String::from("Queued.")))],
        notes: Vec::new(),
        pictures: vec![made_picture(folder.path())],
    });
    let ended = live.next().await.expect("the turn ends");
    assert!(ended.actions.is_empty());
    assert_eq!(ended.unsent, None);
    let heard = heard.lock().expect("unpoisoned");
    assert_eq!(heard[0]["request"]["sdkMcpServers"], json!(["dotori"]));
    assert_eq!(heard[1]["message"]["content"][0]["text"], "Hi.");
    let answered = &heard[2]["response"];
    assert_eq!(answered["request_id"], "m1");
    let reply = &answered["response"]["mcp_response"];
    assert_eq!(reply["id"], 4);
    assert_eq!(reply["result"]["content"][0]["text"], "Queued.");
    let shown = &reply["result"]["content"][1];
    assert_eq!(shown["type"], "image");
    assert_eq!(shown["mimeType"], "image/png");
    assert_eq!(
        shown["data"],
        made_picture(folder.path()).data,
        "the agent sees it before it goes on"
    );
}

#[tokio::test]
async fn codex_gets_dotoris_tools_in_place_of_its_own() {
    let (mut live, heard) = fake(
        Protocol::Codex,
        Box::new(|message| {
            let id = message.get("id").cloned().unwrap_or_default();
            match message["method"].as_str() {
                Some("initialize") => vec![json!({ "id": id, "result": {} })],
                Some("thread/start") => {
                    vec![json!({ "id": id, "result": { "thread": { "id": "t" } } })]
                }
                Some("turn/start") => {
                    vec![
                        json!({ "id": id, "result": { "turn": { "id": "u" } } }),
                        json!({
                            "id": 70,
                            "method": "item/tool/call",
                            "params": {
                                "threadId": "t",
                                "turnId": "u",
                                "callId": "c",
                                "tool": "say",
                                "arguments": say_call(),
                            },
                        }),
                    ]
                }
                None if id == json!(70) => vec![
                    json!({
                        "method": "item/completed",
                        "params": {
                            "threadId": "t",
                            "item": { "type": "agentMessage", "text": "Said it.", "phase": "final_answer" },
                        },
                    }),
                    json!({
                        "method": "turn/completed",
                        "params": { "threadId": "t", "turn": { "id": "u", "status": "completed" } },
                    }),
                ],
                _ => Vec::new(),
            }
        }),
    );
    live.take(Step::Prompt(vec![Piece::Text(String::from("Hi."))]));
    let reply = live.next().await.expect("a call");
    let id = said_hello(&reply);
    live.take(Step::Answer {
        results: vec![(id, Err(String::from("No such thread.")))],
        notes: Vec::new(),
        pictures: Vec::new(),
    });
    let ended = live.next().await.expect("the turn ends");
    assert_eq!(
        ended.unsent.as_ref().map(|unsent| unsent.text.as_str()),
        Some("Said it.")
    );
    let heard = heard.lock().expect("unpoisoned");
    let sent = |name: &str| {
        heard
            .iter()
            .find(|message| message["method"] == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .clone()
    };
    assert_eq!(
        sent("initialize")["params"]["capabilities"]["experimentalApi"],
        true
    );
    let start = sent("thread/start")["params"].clone();
    assert_eq!(start["baseInstructions"], "Be dotori.");
    assert_eq!(start["sandbox"], "read-only");
    assert_eq!(start["approvalPolicy"], "never");
    assert_eq!(start["config"]["features"]["shell_tool"], false);
    let tools: Vec<&str> = start["dynamicTools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(tools, ["say", "end_turn"]);
    let answered = heard
        .iter()
        .find(|message| message["id"] == 70)
        .expect("the call answered");
    assert_eq!(answered["result"]["success"], false);
    assert_eq!(
        answered["result"]["contentItems"][0]["text"],
        "No such thread."
    );
}

#[tokio::test]
async fn a_call_dotori_turns_down_goes_back_to_the_agent_without_a_reply() {
    let (mut live, heard) = fake(
        Protocol::Claude,
        Box::new(|message| match message["type"].as_str() {
            Some("user") => vec![json!({
                "type": "control_request",
                "request_id": "m1",
                "request": {
                    "subtype": "mcp_message",
                    "server_name": "dotori",
                    "message": {
                        "jsonrpc": "2.0",
                        "id": 4,
                        "method": "tools/call",
                        "params": { "name": "say", "arguments": { "text": "No thread." } },
                    },
                },
            })],
            Some("control_response") => vec![json!({
                "type": "result",
                "subtype": "success",
                "is_error": false,
                "result": "Gave up.",
            })],
            _ => Vec::new(),
        }),
    );
    live.take(Step::Prompt(vec![Piece::Text(String::from("Hi."))]));
    let ended = live.next().await.expect("the turn ends");
    assert_eq!(
        ended.unsent.as_ref().map(|unsent| unsent.text.as_str()),
        Some("Gave up.")
    );
    let heard = heard.lock().expect("unpoisoned");
    let reply = &heard[2]["response"]["response"]["mcp_response"];
    assert_eq!(reply["result"]["isError"], true);
}

fn idle(sent: Vec<Turn>) -> Live {
    Live {
        setup: Setup::of("", &[]),
        sent,
        held: Vec::new(),
        busy: false,
        later: Vec::new(),
        ended: false,
        prompts: mpsc::unbounded_channel().0,
        events: mpsc::unbounded_channel().1,
        _tasks: Vec::new(),
    }
}

fn note(text: &str) -> Part {
    Part::Note(String::from(text))
}

fn called(id: &str) -> Turn {
    Turn::Assistant(Said {
        raw: None,
        calls: vec![Use {
            id: String::from(id),
            name: String::from("say"),
            input: say_call().to_string(),
        }],
    })
}

fn result(id: &str, text: &str) -> Part {
    Part::Result(Outcome {
        id: String::from(id),
        from: None,
        text: String::from(text),
        failed: false,
    })
}

#[test]
fn new_words_after_a_finished_turn_are_the_next_prompt() {
    let live = idle(vec![Turn::User(vec![note("a")])]);
    let step = live.follow(&[Turn::User(vec![note("a"), note("b")])]);
    assert_eq!(
        step,
        Some(Step::Prompt(vec![Piece::Text(String::from("b"))]))
    );
    assert_eq!(live.follow(&[Turn::User(vec![note("a")])]), None);
    assert_eq!(live.follow(&[Turn::User(vec![note("z"), note("b")])]), None);
}

#[test]
fn an_agent_whose_repeat_was_held_back_hears_so_in_the_same_session() {
    let thread = ThreadRef::new(0);
    let said = |id: &str, answered: usize, more: bool| Entry::Acted {
        actions: vec![Action::Say {
            thread,
            content: Content::parse("hi").expect("not blank"),
            privately: false,
        }],
        answered,
        trace: Some(trace(vec![String::from(id)])),
        more,
    };
    let mut conversation = vec![Entry::ModelFailed {
        failure: Failure::Other,
        detail: String::from("asked again"),
    }];
    conversation.push(said("a", 1, true));
    let built = |conversation: &[Entry]| {
        transcript::build_for_agent(
            conversation,
            &[],
            &files::Files::default(),
            PROVIDER,
            &reply::zone(None),
            Room::DEFAULT,
        )
    };
    let mut live = idle(built(&conversation));
    live.held.push(Held {
        id: String::from("b"),
        answer: oneshot::channel().0,
    });
    conversation.push(said("b", 2, false));
    conversation.push(Entry::DeliveryFailed {
        thread,
        text: String::from("hi"),
        detail: String::from("already sent"),
    });

    let Some(Step::Answer { results, notes, .. }) = live.follow(&built(&conversation)) else {
        panic!("the call waits for its answer in the session it was made in");
    };

    assert_eq!(results[0].0, "b");
    assert!(notes[0].contains("already sent"), "{notes:?}");
}

#[test]
fn results_answer_the_held_calls_with_what_came_meanwhile() {
    let mut live = idle(vec![Turn::User(vec![note("a")])]);
    live.held.push(Held {
        id: String::from("x"),
        answer: oneshot::channel().0,
    });
    let turns = [
        Turn::User(vec![note("a")]),
        called("x"),
        Turn::User(vec![result("x", "Queued."), note("b")]),
    ];
    assert_eq!(
        live.follow(&turns),
        Some(Step::Answer {
            results: vec![(String::from("x"), Ok(String::from("Queued.")))],
            notes: vec![String::from("b")],
            pictures: Vec::new(),
        })
    );
    let other = [
        Turn::User(vec![note("a")]),
        called("y"),
        Turn::User(vec![result("y", "Queued.")]),
    ];
    assert_eq!(live.follow(&other), None);
}

#[tokio::test]
async fn a_call_still_waiting_hears_what_came_meanwhile_with_its_result() {
    let mut live = idle(Vec::new());
    let (answer, answered) = oneshot::channel();
    live.held.push(Held {
        id: String::from("x"),
        answer,
    });
    live.take(Step::Answer {
        results: vec![(String::from("x"), Ok(String::from("Queued.")))],
        notes: vec![String::from("b")],
        pictures: Vec::new(),
    });
    assert_eq!(answered.await, Ok(Ok(Given::from("Queued.\n\nb"))));
    assert_eq!(live.later, Vec::new());
}

#[tokio::test]
async fn pictures_go_with_the_last_call_that_did_not_fail_and_else_wait_for_the_turn_to_end() {
    let folder = tempfile::tempdir().expect("a folder");
    let picture = made_picture(folder.path());
    let failed = || Err(String::from("No."));
    for (second, heard) in [(Ok(String::from("Here.")), true), (failed(), false)] {
        let mut live = idle(Vec::new());
        let (mut answers, mut results) = (Vec::new(), Vec::new());
        for (id, result) in [("x", failed()), ("y", second), ("z", failed())] {
            let (answer, answered) = oneshot::channel();
            let id = String::from(id);
            live.held.push(Held {
                id: id.clone(),
                answer,
            });
            answers.push(answered);
            results.push((id, result));
        }

        live.take(Step::Answer {
            results,
            notes: Vec::new(),
            pictures: vec![Arc::clone(&picture)],
        });

        let given = answers.remove(1).await.expect("answered");
        let shown = given.map(|given| given.pictures).unwrap_or_default();
        assert_eq!(shown.contains(&picture.path), heard);
        assert_eq!(live.later.is_empty(), heard);
    }
}

#[tokio::test]
async fn what_came_while_the_agent_gave_up_on_its_call_is_its_next_prompt() {
    let (prompts, mut asked) = mpsc::unbounded_channel();
    let (said, events) = mpsc::unbounded_channel();
    let mut live = Live {
        prompts,
        events,
        ..idle(Vec::new())
    };
    live.busy = true;
    live.held.push(Held {
        id: String::from("x"),
        answer: oneshot::channel().0,
    });
    said.send(Event::Ended(Ok(String::new())))
        .expect("listening");
    said.send(Event::Ended(Ok(String::from("Heard."))))
        .expect("listening");
    live.take(Step::Answer {
        results: vec![(String::from("x"), Ok(String::from("Queued.")))],
        notes: vec![String::from("b")],
        pictures: Vec::new(),
    });
    let reply = live.next().await.expect("a turn");
    assert_eq!(asked.try_recv(), Ok(vec![Piece::Text(String::from("b"))]));
    assert_eq!(
        reply.unsent.as_ref().map(|unsent| unsent.text.as_str()),
        Some("Heard.")
    );
}

#[tokio::test]
async fn an_agent_hears_its_end_was_taken_and_its_last_words_are_known_as_a_remark() {
    let (said, events) = mpsc::unbounded_channel();
    let (answer, answered) = oneshot::channel();
    let mut live = Live {
        events,
        ..idle(Vec::new())
    };
    said.send(Event::Called {
        name: String::from("end_turn"),
        input: json!({}),
        answer,
    })
    .expect("listening");
    said.send(Event::Ended(Ok(String::from("Nothing to add."))))
        .expect("listening");

    let reply = live.next().await.expect("the turn ends");

    assert!(answered.await.expect("an answer").is_ok());
    assert!(reply.unsent.expect("its last words").ended);
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_says_nothing_after_a_prompt_ends_the_turn() {
    let (prompts, _asked) = mpsc::unbounded_channel();
    let (_said, events) = mpsc::unbounded_channel();
    let mut live = Live {
        prompts,
        events,
        ..idle(Vec::new())
    };
    live.take(Step::Prompt(vec![Piece::Text(String::from("a"))]));

    let ended = live.next().await.expect_err("no answer");

    assert!(ended.detail.contains("said nothing"), "{}", ended.detail);
}

#[test]
fn a_new_session_hears_the_conversation_retold() {
    let turns = [
        Turn::User(vec![note("a")]),
        called("x"),
        Turn::User(vec![result("x", "Queued."), note("b")]),
    ];
    let prompt = retold(&turns);
    let Piece::Text(earlier) = &prompt[0] else {
        panic!("no retelling: {prompt:?}");
    };
    assert!(earlier.contains("<earlier_turns>"), "{earlier}");
    assert!(
        earlier.contains("<your_call id=\"x\" tool=\"say\">"),
        "{earlier}"
    );
    assert_eq!(prompt.len(), 3);
    assert_eq!(prompt[2], Piece::Text(String::from("b")));
}

#[tokio::test]
async fn an_agent_missing_from_this_pc_fails_as_no_agent() {
    let folder = dotori_testing::place("no-agent");
    let model = AgentModel::new(AgentConfig {
        agent: CodingAgent::Codex,
        program: folder.join("codex"),
        model: None,
        account: None,
        folder,
        hidden_env: Vec::new(),
        system: String::from("Be brief."),
    })
    .expect("Codex may chat");
    let failed = model
        .complete(ModelRequest {
            conversation: Vec::new(),
            tools: Vec::new(),
            context: None,
            attached: Vec::new(),
            time_zone: None,
            topic: None,
            files: dotori_core::llm::FilesHere::default(),
        })
        .await
        .expect_err("no Codex here");
    assert_eq!(failed.failure, Failure::NoAgent);
}

#[tokio::test]
async fn main_chat_over_acp_never_switches_to_auto_mode_or_auto_approves() {
    let mut prompt_id = Value::Null;
    let (mut live, heard) = fake(
        Protocol::Acp,
        Box::new(move |message| {
            let id = message.get("id").cloned().unwrap_or(Value::Null);
            match message["method"].as_str() {
                Some("initialize") => vec![json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "protocolVersion": 1, "agentCapabilities": {} },
                })],
                Some("session/new") => vec![json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "sessionId": "s1",
                        "configOptions": [{
                            "id": "mode",
                            "category": "mode",
                            "currentValue": "default",
                            "options": [
                                { "value": "default", "name": "Default" },
                                { "value": "auto", "name": "Auto" },
                            ],
                        }],
                    },
                })],
                Some("session/prompt") => {
                    prompt_id = id;
                    vec![json!({
                        "jsonrpc": "2.0",
                        "id": 99,
                        "method": "session/request_permission",
                        "params": {
                            "sessionId": "s1",
                            "toolCall": {
                                "toolCallId": "t1",
                                "title": "MCP Tool read_page",
                                "rawInput": { "ServerName": "dotori", "ToolName": "read_page" },
                            },
                            "options": [
                                { "optionId": "no", "name": "Reject", "kind": "reject_once" },
                                { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
                            ],
                        },
                    })]
                }
                None if id == json!(99) => vec![
                    json!({
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {
                            "sessionId": "s1",
                            "update": {
                                "sessionUpdate": "agent_message_chunk",
                                "messageId": "m1",
                                "content": { "type": "text", "text": "Stopped." },
                            },
                        },
                    }),
                    json!({
                        "jsonrpc": "2.0",
                        "id": prompt_id,
                        "result": { "stopReason": "end_turn" },
                    }),
                ],
                _ => Vec::new(),
            }
        }),
    );
    live.take(Step::Prompt(vec![Piece::Text(String::from("Hi."))]));
    let ended = live.next().await.expect("the turn ends");
    assert_eq!(
        ended.unsent.as_ref().map(|unsent| unsent.text.as_str()),
        Some("Stopped.")
    );
    let heard = heard.lock().expect("unpoisoned");
    assert!(
        heard
            .iter()
            .all(|message| message["method"] != "session/set_config_option"
                && message["method"] != "session/set_mode")
    );
    let decision = heard
        .iter()
        .find(|message| message.get("id") == Some(&json!(99)))
        .expect("answered");
    assert_eq!(decision["result"]["outcome"]["optionId"], "no");
}
