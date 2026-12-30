use std::time::Duration;

use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Branch;
use dotori_core::llm::Tokens;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use serde_json::Value;
use serde_json::json;

use crate::llm::BRANCH_SUMMARY;
use crate::llm::SUMMARY_SYSTEM;
use crate::llm::files::Files;
use crate::llm::mock;

use super::*;

const TOOL_REPLY: &str = r#"{"id":"chatcmpl-1","object":"chat.completion","choices":[{"index":0,"message":{"role":"assistant","content":null,"refusal":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"say","arguments":"{\"thread\":0,\"text\":\"hello\",\"done\":true}"}},{"id":"call_2","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a.txt\"}"}}]},"finish_reason":"tool_calls"}]}"#;

fn heard(text: &str) -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new(text),
            address: Address {
                channel: ChannelId::parse("app").expect("valid"),
                place: Place::new("main"),
            },
            sender: Sender {
                id: ExternalUserId::new("me"),
                name: String::from("Me"),
                role: Role::Owner,
            },
            content: Content::parse(text).expect("non-empty"),
            audience: None,
            at: None,
            host: None,
            pc: None,
        },
    }
}

fn request(conversation: Vec<Entry>) -> ModelRequest {
    ModelRequest {
        conversation,
        tools: vec![ToolSpec {
            name: ToolName::own("read_file"),
            description: String::from("Reads a file."),
            input_schema: String::from(r#"{"type":"object"}"#),
        }],
        context: None,
        attached: Vec::new(),
        time_zone: None,
        topic: None,
    }
}

const ALL: Extras = Extras {
    parallel: true,
    cache_control: true,
    reasoning: true,
};

fn config() -> OpenAiCompatibleConfig {
    OpenAiCompatibleConfig::new("http://localhost:11434/v1/", "qwen")
}

fn room(config: &OpenAiCompatibleConfig) -> Room {
    OpenAiCompatible::new(config.clone())
        .expect("client")
        .room()
}

fn sent(config: &OpenAiCompatibleConfig, request: &ModelRequest) -> Value {
    serde_json::from_str(
        &body(config, request, &Files::default(), ALL, room(config)).expect("body"),
    )
    .expect("json")
}

#[test]
fn the_request_starts_with_the_system_prompt_and_lists_function_tools() {
    let body = sent(&config(), &request(vec![heard("hi")]));

    assert_eq!(body["model"], "qwen");
    assert!(body.get("max_tokens").is_none());
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][0]["content"], DEFAULT_SYSTEM);
    assert_eq!(body["messages"][1]["role"], "user");
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["function"]["name"], "say");
    assert_eq!(body["tools"][1]["function"]["parameters"]["type"], "object");
    assert_eq!(body["parallel_tool_calls"], true);
    assert!(body.get("reasoning_effort").is_none());
}

#[test]
fn effort_is_sent_only_when_set_and_only_for_chat_and_branched_summaries() {
    let mut config = config();
    config.effort = Some(String::from("none"));

    let chat = sent(&config, &request(vec![heard("hi")]));
    assert_eq!(chat["reasoning_effort"], "none");

    let branched_summary: Value = serde_json::from_str(
        &summary_body(
            &config,
            &branched("two"),
            &Files::default(),
            ALL,
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");
    assert_eq!(branched_summary["reasoning_effort"], "none");

    let standalone_summary: Value = serde_json::from_str(
        &summary_body(
            &config,
            &branched("gone"),
            &Files::default(),
            ALL,
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");
    assert!(standalone_summary.get("reasoning_effort").is_none());

    let task: Value =
        serde_json::from_str(&task_body(&config, &task_request()).expect("body")).expect("json");
    assert!(task.get("reasoning_effort").is_none());

    config.effort = Some(String::from("   "));
    assert!(
        sent(&config, &request(vec![heard("hi")]))
            .get("reasoning_effort")
            .is_none()
    );
}

#[test]
fn a_reply_is_replayed_with_its_tool_calls_and_answered_by_tool_messages() {
    let reply = parse(TOOL_REPLY).expect("parsed");
    match reply.actions.as_slice() {
        [Action::Say { content, .. }, Action::UseTool(call)] => {
            assert_eq!(content.as_str(), "hello");
            assert_eq!(call.id, ToolCallId::new("call_2"));
            assert_eq!(call.input, r#"{"path":"a.txt"}"#);
        }
        other => panic!("unexpected actions {other:?}"),
    }
    let conversation = vec![
        heard("hi"),
        Entry::Acted {
            actions: reply.actions,
            answered: 1,
            trace: reply.trace,
            more: false,
        },
        Entry::ToolReturned {
            call: ToolCallId::new("call_2"),
            result: Ok(ToolOutput::from("contents")),
        },
        heard("thanks"),
    ];

    let body = sent(&config(), &request(conversation));

    let messages = body["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 6);
    let original: Value = serde_json::from_str(TOOL_REPLY).expect("json");
    assert_eq!(messages[2]["role"], "assistant");
    assert_eq!(
        messages[2]["tool_calls"],
        original["choices"][0]["message"]["tool_calls"]
    );
    assert!(messages[2].get("refusal").is_none());
    assert_eq!(messages[3]["role"], "tool");
    assert_eq!(messages[3]["tool_call_id"], "call_1");
    assert_eq!(messages[4]["tool_call_id"], "call_2");
    assert_eq!(
        messages[4]["content"],
        "<tool_output from=\"read_file\">\ncontents\n</tool_output>"
    );
    assert_eq!(messages[5]["role"], "user");
}

#[test]
fn a_reply_from_another_provider_is_written_as_tool_calls() {
    let conversation = vec![
        heard("hi"),
        Entry::Acted {
            actions: vec![Action::Say {
                thread: ThreadRef::new(0),
                content: Content::parse(String::from("hello")).expect("words"),
                privately: false,
            }],
            answered: 1,
            trace: None,
            more: false,
        },
    ];

    let body = sent(&config(), &request(conversation));

    let call = &body["messages"][2]["tool_calls"][0];
    assert_eq!(call["id"], "call_1_0");
    assert_eq!(call["function"]["name"], "say");
    let arguments: Value =
        serde_json::from_str(call["function"]["arguments"].as_str().expect("text")).expect("json");
    assert_eq!(arguments["text"], "hello");
    assert_eq!(body["messages"][3]["role"], "tool");
}

#[test]
fn a_cut_off_or_filtered_reply_is_a_failure() {
    let cut = r#"{"choices":[{"message":{"role":"assistant","content":"and"},"finish_reason":"length"}]}"#;
    let filtered = r#"{"choices":[{"message":{"role":"assistant","content":null},"finish_reason":"content_filter"}]}"#;

    assert!(parse(cut).expect_err("cut").detail.contains("token limit"));
    assert!(
        parse(filtered)
            .expect_err("filtered")
            .detail
            .contains("declined")
    );
    assert!(
        parse(r#"{"choices":[]}"#)
            .expect_err("empty")
            .detail
            .contains("no choices")
    );
    for text in [cut, filtered, r#"{"choices":[]}"#] {
        assert_eq!(
            parse(text).expect_err("failed").failure,
            Failure::Unfinished
        );
    }
    assert_eq!(
        parse("not json").expect_err("unreadable").failure,
        Failure::Other
    );
}

#[test]
fn a_failed_tool_says_so_in_its_message() {
    let conversation = vec![
        heard("hi"),
        Entry::Acted {
            actions: vec![Action::UseTool(ToolCall {
                id: ToolCallId::new("c"),
                name: String::from("read_file"),
                input: String::from("{}"),
            })],
            answered: 1,
            trace: None,
            more: false,
        },
        Entry::ToolReturned {
            call: ToolCallId::new("c"),
            result: Err(ToolError::new(String::from("no such file"))),
        },
    ];

    let body = sent(&config(), &request(conversation));

    assert_eq!(
        body["messages"][3]["content"],
        "Error: <tool_output from=\"read_file\">\nno such file\n</tool_output>"
    );
}

#[tokio::test]
async fn complete_posts_to_chat_completions_with_the_bearer_key() {
    let (base_url, mut requests) = mock::serve(vec![(200, TOOL_REPLY)]).await;
    let mut config = OpenAiCompatibleConfig::new(format!("{base_url}/v1"), "gpt");
    config.api_key = Some(Secret::new(String::from("sk-test")));
    let mut connector = OpenAiCompatible::new(config).expect("client");
    connector.retry = Retry {
        attempts: 1,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };

    let reply = connector
        .complete(request(vec![heard("hi")]))
        .await
        .expect("reply");

    assert_eq!(reply.actions.len(), 2);
    let captured = requests.recv().await.expect("request");
    let head = captured.head.to_ascii_lowercase();
    assert!(head.starts_with("post /v1/chat/completions http/1.1"));
    assert!(head.contains("authorization: bearer sk-test"));
}

const PARALLEL_REFUSED: &str = r#"{"error":{"message":"Unsupported parameter","type":"invalid_request_error","param":"parallel_tool_calls","code":"unsupported_parameter"}}"#;

#[tokio::test]
async fn a_server_that_turns_down_parallel_calls_is_asked_again_without_them_from_then_on() {
    let (base_url, mut requests) = mock::serve(vec![
        (400, PARALLEL_REFUSED),
        (200, TOOL_REPLY),
        (200, TOOL_REPLY),
    ])
    .await;
    let mut connector = OpenAiCompatible::new(OpenAiCompatibleConfig::new(
        format!("{base_url}/v1"),
        "o3-mini",
    ))
    .expect("client");
    connector.retry = Retry {
        attempts: 1,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };

    let first = connector.complete(request(vec![heard("hi")])).await;
    let second = connector.complete(request(vec![heard("hi")])).await;

    assert_eq!(first.expect("first reply").actions.len(), 2);
    assert_eq!(second.expect("second reply").actions.len(), 2);
    let mut bodies = Vec::new();
    for _ in 0..3 {
        let captured = requests.recv().await.expect("request");
        bodies.push(serde_json::from_str::<Value>(&captured.body).expect("json"));
    }
    assert_eq!(bodies[0]["parallel_tool_calls"], true);
    assert!(bodies[1].get("parallel_tool_calls").is_none());
    assert!(bodies[2].get("parallel_tool_calls").is_none());
}

#[tokio::test]
async fn another_refusal_is_not_sent_again() {
    let (base_url, _requests) = mock::serve(vec![
        (
            400,
            r#"{"error":{"message":"bad model","type":"invalid_request_error"}}"#,
        ),
        (200, TOOL_REPLY),
    ])
    .await;
    let mut connector =
        OpenAiCompatible::new(OpenAiCompatibleConfig::new(format!("{base_url}/v1"), "gpt"))
            .expect("client");
    connector.retry = Retry {
        attempts: 1,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };

    let error = connector
        .complete(request(vec![heard("hi")]))
        .await
        .expect_err("refused");

    assert!(error.detail.contains("bad model"));
}

fn replayed(reply: &str) -> Value {
    let reply = parse(reply).expect("parsed");
    let conversation = vec![
        heard("hi"),
        Entry::Acted {
            actions: reply.actions,
            answered: 1,
            trace: reply.trace,
            more: false,
        },
        heard("next"),
    ];
    sent(&config(), &request(conversation))["messages"][2].clone()
}

fn thought(fields: &str) -> String {
    format!(
        r#"{{"choices":[{{"message":{{"role":"assistant","content":null,{fields},"tool_calls":[{{"id":"call_1","type":"function","function":{{"name":"read_file","arguments":"{{}}"}}}}]}},"finish_reason":"tool_calls"}}]}}"#
    )
}

#[test]
fn a_reply_is_replayed_with_its_thinking_under_the_name_the_server_gave_it() {
    let deepseek = replayed(&thought(r#""reasoning_content":"look first""#));
    assert_eq!(deepseek["reasoning_content"], "look first");
    assert_eq!(deepseek["tool_calls"][0]["id"], "call_1");

    let plain = replayed(&thought(r#""reasoning":"look first""#));
    assert_eq!(plain["reasoning"], "look first");
    assert!(plain.get("reasoning_content").is_none());
}

#[test]
fn thinking_given_under_several_names_goes_back_once() {
    let message = replayed(&thought(
        r#""reasoning":"look","reasoning_content":"look","reasoning_details":[{"type":"reasoning.encrypted","data":"x"}]"#,
    ));
    assert_eq!(message["reasoning_details"][0]["data"], "x");
    assert!(message.get("reasoning").is_none());
    assert!(message.get("reasoning_content").is_none());

    let empty_details = replayed(&thought(
        r#""reasoning_details":[],"reasoning_content":"look""#,
    ));
    assert_eq!(empty_details["reasoning_content"], "look");
    assert!(empty_details.get("reasoning_details").is_none());
}

#[test]
fn a_reply_without_thinking_is_replayed_without_it() {
    for fields in [
        r#""reasoning_content":null"#,
        r#""reasoning_content":"""#,
        r#""refusal":null"#,
    ] {
        assert!(
            replayed(&thought(fields))
                .get("reasoning_content")
                .is_none()
        );
    }
}

#[tokio::test]
async fn a_server_that_turns_down_the_thinking_is_asked_again_without_it_from_then_on() {
    let refused = r#"{"error":{"message":"messages.2: property 'reasoning_content' is unsupported","type":"invalid_request_error"}}"#;
    let (base_url, mut requests) =
        mock::serve(vec![(400, refused), (200, TOOL_REPLY), (200, TOOL_REPLY)]).await;
    let mut connector = OpenAiCompatible::new(OpenAiCompatibleConfig::new(
        format!("{base_url}/v1"),
        "qwen",
    ))
    .expect("client");
    connector.retry = Retry {
        attempts: 1,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };
    let reply = parse(&thought(r#""reasoning_content":"look first""#)).expect("parsed");
    let conversation = vec![
        heard("hi"),
        Entry::Acted {
            actions: reply.actions,
            answered: 1,
            trace: reply.trace,
            more: false,
        },
        heard("next"),
    ];

    for _ in 0..2 {
        connector
            .complete(request(conversation.clone()))
            .await
            .expect("reply");
    }

    let mut shown = Vec::new();
    for _ in 0..3 {
        let captured = requests.recv().await.expect("request");
        let body: Value = serde_json::from_str(&captured.body).expect("json");
        assert_eq!(body["parallel_tool_calls"], true);
        shown.push(body["messages"][2].get("reasoning_content").is_some());
    }
    assert_eq!(shown, [true, false, false]);
}

#[test]
fn only_a_refusal_that_names_the_thinking_field_turns_it_off() {
    let left = |detail: &str| ALL.without_refused(&ModelError::other(String::from(detail)));
    for detail in [
        "unknown field reasoning_details",
        "messages.2.reasoning_content: Extra inputs are not permitted",
        "property 'reasoning' is unsupported",
        r#"{"error":{"message":"Unknown name \"reasoning\" at messages[2]"}}"#,
    ] {
        assert!(
            left(detail).is_some_and(|left| !left.reasoning && left.parallel && left.cache_control),
            "{detail}"
        );
    }
    for detail in [
        "reasoning_effort is not supported",
        "Unsupported parameter: 'reasoning_effort'",
        "the prompt and its reasoning tokens are too long",
        "deepseek-reasoning is overloaded",
    ] {
        assert!(left(detail).is_none(), "{detail}");
    }
}

#[test]
fn a_reply_with_no_content_and_no_calls_is_replayed_with_empty_content() {
    let message = replayed(
        r#"{"choices":[{"message":{"role":"assistant","content":null},"finish_reason":"stop"}]}"#,
    );

    assert_eq!(message["role"], "assistant");
    assert_eq!(message["content"], "");
    assert!(message.get("tool_calls").is_none());
}

#[test]
fn text_with_no_call_is_unsent_and_only_a_recorded_unsent_entry_tells_the_model() {
    let text_only = r#"{"choices":[{"message":{"role":"assistant","content":"It mostly stays the same.","tool_calls":[]},"finish_reason":"stop"}]}"#;
    let reply = parse(text_only).expect("parsed");
    assert_eq!(reply.unsent.as_deref(), Some("It mostly stays the same."));

    let acted = Entry::Acted {
        actions: reply.actions,
        answered: 1,
        trace: reply.trace,
        more: false,
    };
    let quiet = &sent(&config(), &request(vec![heard("hi"), acted.clone()]))["messages"];
    assert_eq!(quiet[2]["content"], "It mostly stays the same.");
    assert!(
        !quiet[3]["content"]
            .as_str()
            .expect("text")
            .contains("Only you saw"),
        "text the model was not asked about again carries no note, so a later turn does not resend it"
    );

    let unsent = Entry::Unsent {
        text: String::from("It mostly stays the same."),
    };
    let told = &sent(&config(), &request(vec![heard("hi"), acted, unsent]))["messages"];
    let note = told[3]["content"].as_str().expect("text");
    assert!(note.contains("Only you saw"));
    assert!(note.contains("already went out, so do not send it again"));
    assert!(note.contains("<unsent>\nIt mostly stays the same.\n</unsent>"));

    let later = &sent(
        &config(),
        &request(vec![
            heard("hi"),
            Entry::Acted {
                actions: Vec::new(),
                answered: 1,
                trace: None,
                more: false,
            },
            Entry::Unsent {
                text: String::from("It mostly stays the same."),
            },
            heard("next"),
        ]),
    )["messages"];
    assert!(
        !later.to_string().contains("Only you saw"),
        "an earlier reminder is not repeated, so it never asks to send old text"
    );
}

#[test]
fn a_reply_with_a_call_or_no_text_is_not_unsent() {
    let blank =
        r#"{"choices":[{"message":{"role":"assistant","content":" "},"finish_reason":"stop"}]}"#;

    assert_eq!(parse(TOOL_REPLY).expect("parsed").unsent, None);
    assert_eq!(parse(blank).expect("parsed").unsent, None);
}

#[test]
fn text_given_as_content_parts_counts_as_text() {
    let parts = r#"{"choices":[{"message":{"role":"assistant","content":[{"type":"text","text":"It mostly stays the same."}]},"finish_reason":"stop"}]}"#;
    let blank_parts = r#"{"choices":[{"message":{"role":"assistant","content":[{"type":"text","text":"  "}]},"finish_reason":"stop"}]}"#;
    assert_eq!(
        parse(parts).expect("parsed").unsent.as_deref(),
        Some("It mostly stays the same."),
        "text in content parts is text too"
    );
    assert_eq!(parse(blank_parts).expect("parsed").unsent, None);
    let thinking = r#"{"choices":[{"message":{"role":"assistant","content":[{"type":"thinking","text":"Let me think."}]},"finish_reason":"stop"}]}"#;
    assert_eq!(
        parse(thinking).expect("parsed").unsent,
        None,
        "only text parts are text"
    );
}

#[test]
fn a_refusal_with_no_call_is_unsent_too() {
    let refused = r#"{"choices":[{"message":{"role":"assistant","content":null,"refusal":"I can't help with that."},"finish_reason":"stop"}]}"#;
    let refused_part = r#"{"choices":[{"message":{"role":"assistant","content":[{"type":"refusal","refusal":"I can't help with that."}]},"finish_reason":"stop"}]}"#;

    assert_eq!(
        parse(refused).expect("parsed").unsent.as_deref(),
        Some("I can't help with that.")
    );
    assert_eq!(
        parse(refused_part).expect("parsed").unsent.as_deref(),
        Some("I can't help with that.")
    );
    let odd = r#"{"choices":[{"message":{"role":"assistant","content":null,"refusal":{"reason":"x"}},"finish_reason":"stop"}]}"#;
    assert_eq!(
        parse(odd)
            .expect("a refusal of another shape is still read")
            .unsent,
        None,
        "a refusal that is not text is not text"
    );
    assert_eq!(
        replayed(refused)["content"],
        "I can't help with that.",
        "the model reads back what it refused with"
    );
}

#[test]
fn an_empty_tool_call_list_is_not_replayed() {
    let message = replayed(
        r#"{"choices":[{"message":{"role":"assistant","content":"ok","tool_calls":[]},"finish_reason":"stop"}]}"#,
    );

    assert_eq!(message["content"], "ok");
    assert!(message.get("tool_calls").is_none());
}

#[test]
fn arguments_given_as_an_object_are_accepted() {
    let reply = parse(r#"{"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"c","type":"function","function":{"name":"read_file","arguments":{"path":"a"}}}]},"finish_reason":"tool_calls"}]}"#).expect("parsed");

    match reply.actions.as_slice() {
        [Action::UseTool(call)] => assert_eq!(call.input, r#"{"path":"a"}"#),
        other => panic!("unexpected actions {other:?}"),
    }
}

const SUMMARY_REPLY: &str = r#"{"id":"chatcmpl-1","object":"chat.completion","choices":[{"index":0,"message":{"role":"assistant","content":"  Open requests\n- none  "},"finish_reason":"stop"}]}"#;

fn summary_request() -> SummaryRequest {
    SummaryRequest {
        previous: None,
        conversation: vec![heard("hi")],
        time_zone: None,
        branch: None,
    }
}

#[test]
fn the_summary_request_is_a_system_prompt_and_one_user_message_without_tools() {
    let mut config = config();
    config.max_tokens = Some(900);

    let body: Value = serde_json::from_str(
        &summary_body(
            &config,
            &summary_request(),
            &Files::default(),
            ALL,
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    let messages = body["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[0]["content"], SUMMARY_SYSTEM);
    assert_eq!(messages[1]["role"], "user");
    assert!(messages[1]["content"].as_str().expect("text").starts_with(
        "<conversation>
"
    ));
    assert_eq!(body["max_tokens"], 900);
    assert!(body.get("tools").is_none());
}

#[test]
fn a_summary_is_the_message_content_trimmed() {
    assert_eq!(
        parse_summary(SUMMARY_REPLY).expect("summary"),
        "Open requests
- none"
    );
}

#[test]
fn a_cut_off_filtered_or_empty_summary_is_a_failure() {
    let cut = r#"{"choices":[{"message":{"role":"assistant","content":"Open"},"finish_reason":"length"}]}"#;
    let filtered = r#"{"choices":[{"message":{"role":"assistant","content":null},"finish_reason":"content_filter"}]}"#;
    let blank =
        r#"{"choices":[{"message":{"role":"assistant","content":" "},"finish_reason":"stop"}]}"#;
    let none =
        r#"{"choices":[{"message":{"role":"assistant","content":null},"finish_reason":"stop"}]}"#;

    assert!(
        parse_summary(cut)
            .expect_err("cut")
            .detail
            .contains("token limit")
    );
    assert!(
        parse_summary(filtered)
            .expect_err("filtered")
            .detail
            .contains("declined")
    );
    assert!(
        parse_summary(blank)
            .expect_err("blank")
            .detail
            .contains("empty summary")
    );
    assert!(
        parse_summary(none)
            .expect_err("none")
            .detail
            .contains("empty summary")
    );
}

#[tokio::test]
async fn summarize_posts_the_summary_request_to_chat_completions() {
    let (base_url, mut requests) = mock::serve(vec![(200, SUMMARY_REPLY)]).await;
    let mut connector =
        OpenAiCompatible::new(OpenAiCompatibleConfig::new(format!("{base_url}/v1"), "gpt"))
            .expect("client");
    connector.retry = Retry {
        attempts: 1,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };

    let summary = connector
        .summarize(summary_request())
        .await
        .expect("summary");

    assert_eq!(
        summary,
        "Open requests
- none"
    );
    let captured = requests.recv().await.expect("request");
    assert!(
        captured
            .head
            .to_ascii_lowercase()
            .starts_with("post /v1/chat/completions http/1.1")
    );
}

fn task_request() -> TaskRequest {
    TaskRequest {
        instructions: String::from("Find the facts."),
        input: String::from("<conversation>hi</conversation>"),
        tool: ToolSpec {
            name: ToolName::own("add_facts"),
            description: String::from("Records facts."),
            input_schema: String::from(
                r#"{"type":"object","properties":{"facts":{"type":"array"}}}"#,
            ),
        },
    }
}

#[test]
fn a_task_request_has_its_own_prompt_and_forces_its_one_tool() {
    let body: Value =
        serde_json::from_str(&task_body(&config(), &task_request()).expect("body")).expect("json");

    let messages = body["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["content"], "Find the facts.");
    assert_eq!(messages[1]["content"], "<conversation>hi</conversation>");
    assert_eq!(body["tools"].as_array().expect("tools").len(), 1);
    assert_eq!(body["tools"][0]["function"]["name"], "add_facts");
    assert_eq!(
        body["tool_choice"],
        serde_json::json!({ "type": "function", "function": { "name": "add_facts" } })
    );
}

#[tokio::test]
async fn a_task_answers_with_the_arguments_of_its_tool_call() {
    let reply = r#"{"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"c","type":"function","function":{"name":"add_facts","arguments":"{\"facts\":[]}"}}]},"finish_reason":"tool_calls"}]}"#;
    let none =
        r#"{"choices":[{"message":{"role":"assistant","content":"no"},"finish_reason":"stop"}]}"#;
    let (base_url, mut requests) = mock::serve(vec![(200, reply), (200, none)]).await;
    let mut connector =
        OpenAiCompatible::new(OpenAiCompatibleConfig::new(format!("{base_url}/v1"), "gpt"))
            .expect("client");
    connector.retry = Retry {
        attempts: 1,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };

    let answer = connector.task(task_request()).await.expect("answer");
    let missing = connector.task(task_request()).await.expect_err("no call");

    assert_eq!(answer, r#"{"facts":[]}"#);
    assert!(missing.detail.contains("did not call `add_facts`"));
    let captured = requests.recv().await.expect("request");
    assert!(
        captured
            .head
            .to_ascii_lowercase()
            .starts_with("post /v1/chat/completions http/1.1")
    );
}

fn nine_long_messages() -> Vec<Entry> {
    (0..9)
        .map(|n| heard(&format!("m{n:02}{}", "가".repeat(20_000))))
        .collect()
}

#[test]
fn a_context_window_makes_the_request_carry_less() {
    let conversation = nine_long_messages();
    let mut small = config();
    small.context_window = Some(130_000);

    let whole = sent(&config(), &request(conversation.clone())).to_string();
    let cut = sent(&small, &request(conversation)).to_string();

    assert!(whole.contains("m00"));
    assert!(!cut.contains("m00"));
    assert!(cut.contains("m08"));
}

#[test]
fn the_model_reports_the_room_its_context_window_leaves() {
    let mut config = config();
    assert_eq!(
        OpenAiCompatible::new(config.clone())
            .expect("client")
            .room(),
        Room::DEFAULT
    );

    config.context_window = Some(400_000);
    assert_eq!(
        OpenAiCompatible::new(config.clone())
            .expect("client")
            .room(),
        Room::for_window(400_000, 16_000)
    );

    config.max_tokens = Some(8_000);
    assert_eq!(
        OpenAiCompatible::new(config).expect("client").room(),
        Room::for_window(400_000, 8_000)
    );
}

fn said_back(answered: usize) -> Entry {
    Entry::Acted {
        actions: vec![Action::Say {
            thread: ThreadRef::new(0),
            content: Content::parse(String::from("noted")).expect("words"),
            privately: false,
        }],
        answered,
        trace: None,
        more: false,
    }
}

fn last_asked() -> Vec<Entry> {
    vec![heard("one"), said_back(1), heard("two")]
}

fn branched(kept: &str) -> SummaryRequest {
    let mut conversation = last_asked();
    conversation.push(said_back(3));
    SummaryRequest {
        previous: None,
        conversation: vec![heard("one")],
        time_zone: None,
        branch: Some(Branch {
            request: request(conversation),
            kept: MessageRef {
                channel: ChannelId::parse("app").expect("valid"),
                id: ExternalMessageId::new(kept),
            },
        }),
    }
}

#[test]
fn a_summary_asked_as_the_next_turn_starts_with_the_last_request_and_asks_at_its_end() {
    let main = sent(&config(), &request(last_asked()));

    let branch: Value = serde_json::from_str(
        &summary_body(
            &config(),
            &branched("two"),
            &Files::default(),
            ALL,
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    for field in ["model", "tools", "parallel_tool_calls", "cache_control"] {
        assert_eq!(branch[field], main[field], "{field}");
    }
    let (main, branch) = (
        main["messages"].as_array().expect("messages"),
        branch["messages"].as_array().expect("messages"),
    );
    assert_eq!(branch[..main.len()], main[..]);
    let ask = branch.last().expect("a message");
    assert_eq!(ask["role"], "user");
    let ask = ask["content"].as_str().expect("text");
    assert!(ask.contains(BRANCH_SUMMARY));
    assert!(ask.ends_with(">\ntwo\n</message>"));
}

#[test]
fn a_summary_whose_message_is_not_in_the_conversation_is_asked_on_its_own() {
    let body: Value = serde_json::from_str(
        &summary_body(
            &config(),
            &branched("gone"),
            &Files::default(),
            ALL,
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    assert_eq!(body["messages"][0]["content"], SUMMARY_SYSTEM);
    assert!(body.get("tools").is_none());
}

#[test]
fn a_summary_that_calls_a_tool_is_a_failure() {
    let error = parse_summary(TOOL_REPLY).expect_err("a tool call");

    assert_eq!(error.failure, Failure::Unfinished);
    assert!(error.detail.contains("called a tool"));
}

#[test]
fn the_cache_the_server_read_is_told_from_its_usage() {
    let line = tokens(
        r#"{"choices":[],"usage":{"prompt_tokens":1000,"prompt_tokens_details":{"cached_tokens":900,"cache_write_tokens":0}}}"#,
    ).map(|tokens| cache_line(PROVIDER, &tokens));

    assert_eq!(
        line.as_deref(),
        Some("openai-compatible summary read 900 of 1000 input tokens from the cache")
    );
}

#[test]
fn the_request_asks_a_server_that_caches_only_what_is_marked_to_cache_it() {
    let body = sent(&config(), &request(vec![heard("hi")]));

    assert_eq!(body["cache_control"], json!({ "type": "ephemeral" }));
}

const CACHE_CONTROL_REFUSED: &str = r#"{"error":{"message":"Unrecognized request argument supplied: cache_control","type":"invalid_request_error"}}"#;

#[tokio::test]
async fn a_server_that_turns_down_the_cache_mark_is_asked_again_without_it_from_then_on() {
    let (base_url, mut requests) = mock::serve(vec![
        (400, CACHE_CONTROL_REFUSED),
        (200, TOOL_REPLY),
        (200, SUMMARY_REPLY),
    ])
    .await;
    let mut connector = OpenAiCompatible::new(OpenAiCompatibleConfig::new(
        format!("{base_url}/v1"),
        "qwen",
    ))
    .expect("client");
    connector.retry = Retry {
        attempts: 1,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };

    let reply = connector.complete(request(vec![heard("hi")])).await;
    let summary = connector.summarize(branched("two")).await;

    assert_eq!(reply.expect("reply").actions.len(), 2);
    assert_eq!(summary.expect("summary"), "Open requests\n- none");
    let mut bodies = Vec::new();
    for _ in 0..3 {
        let captured = requests.recv().await.expect("request");
        bodies.push(serde_json::from_str::<Value>(&captured.body).expect("json"));
    }
    assert!(bodies[0].get("cache_control").is_some());
    assert!(bodies[1].get("cache_control").is_none());
    assert_eq!(bodies[1]["parallel_tool_calls"], true);
    assert!(bodies[2].get("cache_control").is_none());
}

const CACHED_REPLY: &str = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"say","arguments":"{\"thread\":0,\"text\":\"hello\",\"done\":true}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":1000,"prompt_tokens_details":{"cached_tokens":0,"cache_write_tokens":900}}}"#;

#[tokio::test]
async fn a_server_is_taken_to_cache_for_five_minutes_once_its_usage_shows_a_cache() {
    let (base_url, _requests) = mock::serve(vec![(200, TOOL_REPLY), (200, CACHED_REPLY)]).await;
    let connector = OpenAiCompatible::new(OpenAiCompatibleConfig::new(
        format!("{base_url}/v1"),
        "qwen",
    ))
    .expect("client");

    connector
        .complete(request(vec![heard("hi")]))
        .await
        .expect("reply");
    assert_eq!(connector.cache(), None);
    connector
        .complete(request(vec![heard("hi")]))
        .await
        .expect("reply");

    assert_eq!(connector.cache(), Some(Duration::from_secs(300)));
}

#[test]
fn a_picture_the_owner_sent_goes_as_an_image_url_part_after_the_message() {
    let (heard, files) = Files::picture_sent(heard("look"));
    let body: Value = serde_json::from_str(
        &body(&config(), &request(vec![heard]), &files, ALL, Room::DEFAULT).expect("body"),
    )
    .expect("json");

    let content = &body["messages"][1]["content"];
    assert_eq!(content[0]["type"], "text");
    assert!(content[0]["text"].as_str().expect("text").contains("look"));
    assert_eq!(
        content[1],
        json!({ "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } })
    );
}

#[test]
fn the_cached_and_cache_written_input_are_counted_apart_from_the_fresh_input() {
    let tokens = tokens(
        r#"{"choices":[],"usage":{"prompt_tokens":1000,"completion_tokens":12,"prompt_tokens_details":{"cached_tokens":600,"cache_write_tokens":300}}}"#,
    );

    assert_eq!(
        tokens,
        Some(Tokens {
            input: 100,
            cache_read: 600,
            cache_write: 300,
            output: 12,
        })
    );
}

#[tokio::test]
async fn a_reply_counts_its_tokens_on_the_meter() {
    let (base_url, _requests) = mock::serve(vec![(200, CACHED_REPLY)]).await;
    let kept = Arc::new(mock::Kept::default());
    let mut config = OpenAiCompatibleConfig::new(base_url, "qwen");
    config.meter = Some(Arc::clone(&kept) as Arc<dyn Meter>);

    OpenAiCompatible::new(config)
        .expect("client")
        .complete(request(vec![heard("hi")]))
        .await
        .expect("reply");

    assert_eq!(
        kept.counts(),
        vec![(
            String::from("qwen"),
            Work::Reply,
            Tokens {
                input: 100,
                cache_write: 900,
                ..Tokens::default()
            }
        )]
    );
}

#[tokio::test]
async fn a_server_that_lists_no_window_is_asked_for_its_props() {
    let listing = r#"{"data":[{"id":"gpt"}]}"#;
    let props = r#"{"default_generation_settings":{"n_ctx":32768}}"#;
    let (base_url, mut requests) = mock::serve(vec![(200, listing), (200, props)]).await;
    let model = OpenAiCompatible::new(OpenAiCompatibleConfig::new(format!("{base_url}/v1"), "gpt"))
        .expect("client");

    model.measure().await;

    let first = requests
        .recv()
        .await
        .expect("listing")
        .head
        .to_ascii_lowercase();
    let second = requests
        .recv()
        .await
        .expect("props")
        .head
        .to_ascii_lowercase();
    assert!(first.starts_with("get /v1/models http/1.1"));
    assert!(second.starts_with("get /props http/1.1"));
    assert_eq!(model.room(), Room::for_window(32_768, DEFAULT_REPLY_TOKENS));
}
