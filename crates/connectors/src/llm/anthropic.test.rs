use std::time::Duration;

use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Branch;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;

use super::*;
use crate::llm::BRANCH_SUMMARY;
use crate::llm::files::Files;
use crate::llm::mock;

const TOOL_REPLY: &str = r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-sonnet-5-6","content":[{"type":"thinking","thinking":"They said hi.","signature":"sig"},{"type":"tool_use","id":"toolu_1","name":"say","input":{"thread":0,"text":"hello","done":true}},{"type":"tool_use","id":"toolu_2","name":"read_file","input":{"path":"a.txt"}}],"stop_reason":"tool_use","stop_details":null,"usage":{"input_tokens":10,"output_tokens":5}}"#;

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
            input_schema: String::from(
                r#"{"type":"object","properties":{"path":{"type":"string"}}}"#,
            ),
        }],
        context: None,
        attached: Vec::new(),
        time_zone: None,
        topic: None,
    }
}

fn room(config: &AnthropicConfig) -> Room {
    Anthropic::new(config.clone()).expect("client").room()
}

fn sent(config: &AnthropicConfig, request: &ModelRequest) -> Value {
    serde_json::from_str(&body(config, request, &Files::default(), room(config)).expect("body"))
        .expect("json")
}

#[test]
fn the_request_asks_for_adaptive_thinking_auto_tools_and_default_fallbacks() {
    let config = AnthropicConfig::new("key");

    let body = sent(&config, &request(vec![heard("hi")]));

    assert_eq!(body["model"], "claude-sonnet-5-6");
    assert_eq!(body["max_tokens"], 16000);
    assert_eq!(body["system"][0]["text"], DEFAULT_SYSTEM);
    assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(body["thinking"]["type"], "adaptive");
    assert_eq!(
        body["thinking"]["block_binding"]["prefix_mismatch_behavior"],
        "drop_block"
    );
    assert_eq!(body["tool_choice"]["type"], "auto");
    assert_eq!(body["fallbacks"], "default");
    assert!(body.get("output_config").is_none());
    assert!(body.get("temperature").is_none());
    let names: Vec<&str> = body["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|t| t["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["say", "read_file"]);
    assert_eq!(
        body["tools"][1]["input_schema"]["properties"]["path"]["type"],
        "string"
    );
    assert_eq!(body["messages"][0]["role"], "user");
    assert!(
        body["messages"][0]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("hi")
    );
}

#[test]
fn effort_is_sent_only_when_set() {
    let mut config = AnthropicConfig::new("key");
    config.effort = Some(String::from("low"));

    let body = sent(&config, &request(vec![heard("hi")]));

    assert_eq!(body["output_config"]["effort"], "low");
}

#[test]
fn an_invalid_tool_schema_fails_the_request_before_sending() {
    let mut request = request(vec![heard("hi")]);
    request.tools[0].input_schema = String::from("not json");

    let error = body(
        &AnthropicConfig::new("key"),
        &request,
        &Files::default(),
        Room::DEFAULT,
    )
    .expect_err("rejected");

    assert!(error.detail.contains("read_file"));
}

#[test]
fn a_reply_becomes_actions_and_is_replayed_unchanged() {
    let reply = parse(TOOL_REPLY).expect("parsed");

    match reply.actions.as_slice() {
        [
            Action::Say {
                thread, content, ..
            },
            Action::UseTool(call),
        ] => {
            assert_eq!(thread.get(), 0);
            assert_eq!(content.as_str(), "hello");
            assert_eq!(call.id.as_str(), "toolu_2");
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
    ];

    let body = sent(&AnthropicConfig::new("key"), &request(conversation));

    let original: Value = serde_json::from_str(TOOL_REPLY).expect("json");
    assert_eq!(body["messages"][1]["role"], "assistant");
    assert_eq!(body["messages"][1]["content"], original["content"]);
    let results = body["messages"][2]["content"].as_array().expect("content");
    assert_eq!(results[0]["tool_use_id"], "toolu_1");
    assert_eq!(results[1]["tool_use_id"], "toolu_2");
    assert_eq!(results[1]["is_error"], true);
}

#[test]
fn a_refusal_and_a_cut_off_reply_are_failures() {
    let refused = r#"{"content":[],"stop_reason":"refusal","stop_details":{"type":"refusal","category":"cyber"}}"#;
    let cut = r#"{"content":[{"type":"text","text":"and then"}],"stop_reason":"max_tokens"}"#;

    assert!(
        parse(refused)
            .expect_err("refused")
            .detail
            .contains("cyber")
    );
    assert!(parse(cut).expect_err("cut").detail.contains("token limit"));
    assert_eq!(
        parse(refused).expect_err("refused").failure,
        Failure::Unfinished
    );
    assert_eq!(parse(cut).expect_err("cut").failure, Failure::Unfinished);
    assert_eq!(
        parse("not json").expect_err("unreadable").failure,
        Failure::Other
    );
}

#[test]
fn an_empty_reply_keeps_no_trace() {
    let reply = parse(r#"{"content":[],"stop_reason":"end_turn"}"#).expect("parsed");

    assert!(reply.actions.is_empty());
    assert!(reply.trace.is_none());
}

#[test]
fn text_with_no_tool_use_is_unsent() {
    let text_only = parse(
        r#"{"content":[{"type":"thinking","thinking":"done","signature":"s"},{"type":"text","text":"It mostly stays the same."}],"stop_reason":"end_turn"}"#,
    )
    .expect("parsed");

    assert_eq!(
        text_only.unsent.as_deref(),
        Some("It mostly stays the same.")
    );
    assert!(text_only.trace.is_some());
    assert_eq!(parse(TOOL_REPLY).expect("parsed").unsent, None);
}

#[test]
fn foreign_tool_ids_are_rewritten_into_what_claude_accepts() {
    assert_eq!(id_claude_accepts("call_ab.c:1"), "call_ab_c_1");
    assert_eq!(id_claude_accepts("toolu_01-x"), "toolu_01-x");
}

#[test]
fn the_api_key_never_shows_in_debug_output() {
    let text = format!("{:?}", AnthropicConfig::new("sk-secret"));

    assert!(!text.contains("sk-secret"));
}

fn connector(base_url: String) -> Anthropic {
    let mut config = AnthropicConfig::new("sk-test");
    config.base_url = base_url;
    let mut connector = Anthropic::new(config).expect("client");
    connector.retry = Retry {
        attempts: 3,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };
    connector
}

#[tokio::test]
async fn complete_posts_to_the_messages_api_with_its_headers() {
    let (base_url, mut requests) = mock::serve(vec![(200, TOOL_REPLY)]).await;

    let reply = connector(base_url)
        .complete(request(vec![heard("hi")]))
        .await
        .expect("reply");

    assert_eq!(reply.actions.len(), 2);
    let captured = requests.recv().await.expect("request");
    let head = captured.head.to_ascii_lowercase();
    assert!(head.starts_with("post /v1/messages http/1.1"));
    assert!(head.contains("x-api-key: sk-test"));
    assert!(head.contains("anthropic-version: 2026-10-21"));
    assert!(head.contains(
        "anthropic-beta: server-side-fallback-2026-07-01,thinking-binding-controls-2026-08-01"
    ));
    let body: Value = serde_json::from_str(&captured.body).expect("json body");
    assert_eq!(body["model"], "claude-sonnet-5-6");
}

#[tokio::test]
async fn an_overloaded_api_is_tried_again() {
    let overloaded =
        r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
    let (base_url, _requests) = mock::serve(vec![(529, overloaded), (200, TOOL_REPLY)]).await;

    let reply = connector(base_url)
        .complete(request(vec![heard("hi")]))
        .await;

    assert_eq!(reply.expect("second try").actions.len(), 2);
}

#[tokio::test]
async fn a_model_with_a_smaller_window_is_asked_again_with_less_and_keeps_it() {
    let too_long = r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 230000 tokens > 200000 maximum"}}"#;
    let (base_url, mut requests) = mock::serve(vec![(400, too_long), (200, TOOL_REPLY)]).await;
    let model = connector(base_url);
    assert_eq!(model.room(), Room::DEFAULT);

    let reply = model
        .complete(request(nine_long_messages()))
        .await
        .expect("second try");

    assert_eq!(reply.actions.len(), 2);
    let first = requests.recv().await.expect("first request").body;
    let second = requests.recv().await.expect("second request").body;
    assert!(first.contains("m00"));
    assert!(!second.contains("m00"));
    assert!(second.contains("m08"));
    assert_eq!(model.room(), Room::for_window(200_000, DEFAULT_MAX_TOKENS));
}

#[tokio::test]
async fn a_request_a_smaller_window_cannot_shorten_is_sent_once_and_keeps_the_window() {
    let too_long = r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long"}}"#;
    let (base_url, mut requests) = mock::serve(vec![(400, too_long), (200, TOOL_REPLY)]).await;
    let model = connector(base_url);

    let error = model
        .complete(request(vec![heard("hi")]))
        .await
        .expect_err("it does not fit");

    assert!(error.detail.contains("prompt is too long"), "{error:?}");
    requests.recv().await.expect("the one request");
    assert!(requests.try_recv().is_err(), "the same request went again");
    assert_eq!(model.room(), Room::DEFAULT);
}

#[tokio::test]
async fn a_bad_request_fails_at_once_with_the_api_message() {
    let bad = r#"{"type":"error","error":{"type":"invalid_request_error","message":"messages: roles must alternate"}}"#;
    let (base_url, _requests) = mock::serve(vec![(400, bad), (200, TOOL_REPLY)]).await;

    let error = connector(base_url)
        .complete(request(vec![heard("hi")]))
        .await
        .expect_err("failed");

    assert!(error.detail.contains("400"));
    assert!(
        error
            .detail
            .contains("invalid_request_error messages: roles must alternate")
    );
}

#[tokio::test]
async fn retries_stop_after_the_last_attempt() {
    let busy = r#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#;
    let (base_url, _requests) = mock::serve(vec![
        (429, busy),
        (429, busy),
        (429, busy),
        (200, TOOL_REPLY),
    ])
    .await;

    let error = connector(base_url)
        .complete(request(vec![heard("hi")]))
        .await
        .expect_err("gave up");

    assert!(error.detail.contains("after 3 attempts"));
}

#[test]
fn a_reply_with_a_blank_text_block_is_not_replayed_raw() {
    let reply = parse(r#"{"content":[{"type":"text","text":""},{"type":"tool_use","id":"toolu_1","name":"say","input":{"thread":0,"text":"hi","done":true}}],"stop_reason":"tool_use"}"#).expect("parsed");

    assert_eq!(reply.actions.len(), 1);
    assert!(reply.trace.is_none());
}

#[test]
fn the_app_context_follows_the_system_prompt_in_its_own_cached_block() {
    let config = AnthropicConfig::new("key");
    let mut asked = request(vec![heard("hi")]);
    asked.context = Some(String::from("The owner likes tea."));

    let body = sent(&config, &asked);

    let system = body["system"].as_array().expect("system");
    assert_eq!(system.len(), 2);
    assert_eq!(system[0]["text"], DEFAULT_SYSTEM);
    assert_eq!(system[0]["cache_control"]["type"], "ephemeral");
    assert_eq!(system[1]["text"], "The owner likes tea.");
    assert_eq!(system[1]["cache_control"]["type"], "ephemeral");
}

#[test]
fn a_blank_app_context_adds_no_second_system_block() {
    let config = AnthropicConfig::new("key");
    let mut asked = request(vec![heard("hi")]);
    asked.context = Some(String::from("  \n\t "));

    let body = sent(&config, &asked);

    let system = body["system"].as_array().expect("system");
    assert_eq!(system.len(), 1);
    assert_eq!(system[0]["text"], DEFAULT_SYSTEM);
    assert_eq!(system[0]["cache_control"]["type"], "ephemeral");
}

#[test]
fn changing_the_app_context_keeps_the_first_system_breakpoint_within_four_total() {
    let config = AnthropicConfig::new("key");
    let conversation = vec![
        heard("one"),
        said_back(1),
        heard("two"),
        said_back(3),
        heard("three"),
    ];
    let mut before = request(conversation.clone());
    before.context = Some(String::from("The owner likes tea."));
    let mut after = request(conversation);
    after.context = Some(String::from("The owner likes coffee."));

    let first = sent(&config, &before);
    let second = sent(&config, &after);

    assert_eq!(first["system"][0], second["system"][0]);
    assert_ne!(first["system"][1], second["system"][1]);
    let system_marks = second["system"]
        .as_array()
        .expect("system")
        .iter()
        .filter(|block| block.get("cache_control").is_some())
        .count();
    let message_marks = second["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .flat_map(|message| message["content"].as_array().expect("content"))
        .filter(|block| block.get("cache_control").is_some())
        .count();
    assert_eq!(system_marks + message_marks, 4);
}

#[test]
fn the_last_two_user_turns_end_where_the_next_request_can_read_the_cache() {
    let config = AnthropicConfig::new("key");
    let said = |answered| Entry::Acted {
        actions: vec![Action::Say {
            thread: ThreadRef::new(0),
            content: Content::parse(String::from("ok")).expect("words"),
            privately: false,
        }],
        answered,
        trace: None,
        more: false,
    };
    let conversation = vec![heard("one"), said(1), heard("two"), said(3), heard("three")];

    let body = sent(&config, &request(conversation));

    let marked: Vec<(String, bool)> = body["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .flat_map(|message| {
            let role = message["role"].as_str().expect("role").to_owned();
            message["content"]
                .as_array()
                .expect("content")
                .iter()
                .map(move |block| (role.clone(), block.get("cache_control").is_some()))
                .collect::<Vec<_>>()
        })
        .filter(|(_, marked)| *marked)
        .collect();
    assert_eq!(
        marked,
        [(String::from("user"), true), (String::from("user"), true)]
    );
    let last = body["messages"].as_array().expect("messages").len() - 1;
    let last_block = body["messages"][last]["content"]
        .as_array()
        .expect("content")
        .len()
        - 1;
    assert_eq!(
        body["messages"][last]["content"][last_block]["cache_control"]["type"],
        "ephemeral"
    );
    assert!(
        body["messages"][0]["content"][0]
            .get("cache_control")
            .is_none()
    );
}

#[test]
fn a_user_turn_that_ends_in_a_tool_result_is_marked_on_the_result() {
    let config = AnthropicConfig::new("key");
    let conversation = vec![
        heard("read it"),
        Entry::Acted {
            actions: vec![Action::UseTool(ToolCall {
                id: ToolCallId::new("toolu_1"),
                name: String::from("read_file"),
                input: String::from(r#"{"path":"a.txt"}"#),
            })],
            answered: 1,
            trace: None,
            more: false,
        },
        Entry::ToolReturned {
            call: ToolCallId::new("toolu_1"),
            result: Ok(ToolOutput::from("contents")),
        },
    ];

    let body = sent(&config, &request(conversation));

    let last = &body["messages"][2]["content"][0];
    assert_eq!(last["type"], "tool_result");
    assert_eq!(last["cache_control"]["type"], "ephemeral");
    assert_eq!(
        body["messages"][0]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
}

#[test]
fn a_model_without_list_providers_is_not_offered_delegate() {
    let config = AnthropicConfig::new("key");

    let body = sent(&config, &request(vec![heard("hi")]));

    let names: Vec<&str> = body["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names, ["say", "read_file"]);
}

#[test]
fn the_listed_models_keep_their_order_and_names() {
    let names = model_names(
        r#"{"data":[{"type":"model","id":"claude-opus-5-5","display_name":"Claude Opus 5.5","created_at":"2026-10-01T00:00:00Z"},{"type":"model","id":"claude-haiku-4-5"}],"has_more":false}"#,
    );

    assert_eq!(
        names,
        Some(vec![
            (
                String::from("claude-opus-5-5"),
                String::from("Claude Opus 5.5")
            ),
            (
                String::from("claude-haiku-4-5"),
                String::from("claude-haiku-4-5")
            ),
        ])
    );
}

const SUMMARY_REPLY: &str = r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-sonnet-5-6","content":[{"type":"thinking","thinking":"hm","signature":"sig"},{"type":"text","text":"  Open requests\n- none"},{"type":"text","text":"\n- more  "}],"stop_reason":"end_turn","stop_details":null,"usage":{"input_tokens":10,"output_tokens":5}}"#;

fn summary_request() -> SummaryRequest {
    SummaryRequest {
        previous: Some(String::from("before")),
        conversation: vec![heard("hi")],
        time_zone: Some(String::from("UTC")),
        branch: None,
    }
}

#[test]
fn the_summary_request_has_the_prompt_the_input_and_nothing_else() {
    let body: Value = serde_json::from_str(
        &summary_body(
            &AnthropicConfig::new("key"),
            &summary_request(),
            &Files::default(),
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    assert_eq!(body["model"], "claude-sonnet-5-6");
    assert_eq!(body["max_tokens"], 16000);
    assert_eq!(body["fallbacks"], "default");
    assert_eq!(body["system"].as_array().expect("system").len(), 1);
    assert_eq!(body["system"][0]["text"], SUMMARY_SYSTEM);
    assert_eq!(body["messages"].as_array().expect("messages").len(), 1);
    assert_eq!(body["messages"][0]["role"], "user");
    let input = body["messages"][0]["content"].as_str().expect("text");
    assert!(input.starts_with(
        "<previous_summary>
before
"
    ));
    assert!(input.contains("<conversation>"));
    for absent in ["tools", "tool_choice", "thinking", "output_config"] {
        assert!(body.get(absent).is_none(), "{absent}");
    }
    assert!(!body.to_string().contains("cache_control"));
}

#[test]
fn a_summary_is_the_text_blocks_joined_and_trimmed() {
    assert_eq!(
        parse_summary(SUMMARY_REPLY).expect("summary"),
        "Open requests
- none
- more"
    );
}

#[test]
fn a_cut_off_refused_or_empty_summary_is_a_failure() {
    let cut = r#"{"content":[{"type":"text","text":"Open"}],"stop_reason":"max_tokens"}"#;
    let refused = r#"{"content":[],"stop_reason":"refusal","stop_details":{"category":"cyber"}}"#;
    let blank = r#"{"content":[{"type":"text","text":"  "}],"stop_reason":"end_turn"}"#;
    let thought = r#"{"content":[{"type":"thinking","thinking":"hm","signature":"s"}],"stop_reason":"end_turn"}"#;

    assert!(
        parse_summary(cut)
            .expect_err("cut")
            .detail
            .contains("token limit")
    );
    assert!(
        parse_summary(refused)
            .expect_err("refused")
            .detail
            .contains("cyber")
    );
    assert!(
        parse_summary(blank)
            .expect_err("blank")
            .detail
            .contains("empty summary")
    );
    assert!(
        parse_summary(thought)
            .expect_err("thought")
            .detail
            .contains("empty summary")
    );
}

#[tokio::test]
async fn summarize_posts_the_summary_request_to_the_messages_api() {
    let (base_url, mut requests) = mock::serve(vec![(200, SUMMARY_REPLY)]).await;

    let summary = connector(base_url)
        .summarize(summary_request())
        .await
        .expect("summary");

    assert_eq!(
        summary,
        "Open requests
- none
- more"
    );
    let captured = requests.recv().await.expect("request");
    let head = captured.head.to_ascii_lowercase();
    assert!(head.starts_with("post /v1/messages http/1.1"));
    assert!(head.contains("x-api-key: sk-test"));
    let body: Value = serde_json::from_str(&captured.body).expect("json body");
    assert_eq!(body["system"][0]["text"], SUMMARY_SYSTEM);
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
fn a_task_request_has_its_own_prompt_and_offers_its_one_tool_without_forcing_it() {
    let body: Value = serde_json::from_str(
        &task_body(&AnthropicConfig::new("key"), &task_request()).expect("body"),
    )
    .expect("json");

    assert_eq!(body["system"][0]["text"], "Find the facts.");
    assert_eq!(body["messages"].as_array().expect("messages").len(), 1);
    assert_eq!(
        body["messages"][0]["content"],
        "<conversation>hi</conversation>"
    );
    assert_eq!(body["tools"].as_array().expect("tools").len(), 1);
    assert_eq!(body["tools"][0]["name"], "add_facts");
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    assert_eq!(body["tool_choice"]["type"], "auto");
    assert!(body.get("thinking").is_none());
    assert!(!body.to_string().contains(DEFAULT_SYSTEM));
}

#[tokio::test]
async fn a_task_answers_with_the_input_of_its_tool_call() {
    let reply = r#"{"content":[{"type":"text","text":"ok"},{"type":"tool_use","id":"t","name":"add_facts","input":{"facts":[]}}],"stop_reason":"tool_use"}"#;
    let other = r#"{"content":[{"type":"tool_use","id":"t","name":"say","input":{}}],"stop_reason":"tool_use"}"#;
    let (base_url, mut requests) = mock::serve(vec![(200, reply), (200, other)]).await;
    let connector = connector(base_url);

    let answer = connector.task(task_request()).await.expect("answer");
    let missing = connector.task(task_request()).await.expect_err("no call");

    assert_eq!(answer, r#"{"facts":[]}"#);
    assert!(missing.detail.contains("did not call `add_facts`"));
    let captured = requests.recv().await.expect("request");
    assert!(
        captured
            .head
            .to_ascii_lowercase()
            .starts_with("post /v1/messages http/1.1")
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
    let mut small = AnthropicConfig::new("key");
    small.context_window = Some(130_000);

    let whole = sent(&AnthropicConfig::new("key"), &request(conversation.clone())).to_string();
    let cut = sent(&small, &request(conversation)).to_string();

    assert!(whole.contains("m00"));
    assert!(!cut.contains("m00"));
    assert!(cut.contains("m08"));
}

#[test]
fn the_model_reports_the_room_its_context_window_leaves() {
    let mut config = AnthropicConfig::new("key");
    assert_eq!(
        Anthropic::new(config.clone()).expect("client").room(),
        Room::DEFAULT
    );

    config.context_window = Some(400_000);
    config.max_tokens = 20_000;

    assert_eq!(
        Anthropic::new(config).expect("client").room(),
        Room::for_window(400_000, 20_000)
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

fn unmarked(messages: &Value) -> Vec<Value> {
    let mut messages = messages.as_array().expect("messages").clone();
    for message in &mut messages {
        for block in message["content"].as_array_mut().into_iter().flatten() {
            if let Some(block) = block.as_object_mut() {
                block.remove("cache_control");
            }
        }
    }
    messages
}

#[test]
fn a_summary_asked_as_the_next_turn_starts_with_the_last_request_and_asks_at_its_end() {
    let config = AnthropicConfig::new("key");
    let main = sent(&config, &request(last_asked()));

    let branch: Value = serde_json::from_str(
        &summary_body(&config, &branched("two"), &Files::default(), Room::DEFAULT).expect("body"),
    )
    .expect("json");

    for field in [
        "model",
        "max_tokens",
        "system",
        "tools",
        "tool_choice",
        "thinking",
        "fallbacks",
    ] {
        assert_eq!(branch[field], main[field], "{field}");
    }
    let (main, branch) = (unmarked(&main["messages"]), unmarked(&branch["messages"]));
    assert_eq!(branch[..main.len()], main[..]);
    let ask = branch.last().expect("a turn")["content"]
        .as_array()
        .expect("blocks")
        .last()
        .expect("a block")["text"]
        .as_str()
        .expect("text")
        .to_owned();
    assert!(ask.starts_with(BRANCH_SUMMARY));
    assert!(ask.ends_with(">\ntwo\n</message>"));
}

#[test]
fn a_summary_whose_message_is_not_in_the_conversation_is_asked_on_its_own() {
    let body: Value = serde_json::from_str(
        &summary_body(
            &AnthropicConfig::new("key"),
            &branched("gone"),
            &Files::default(),
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    assert_eq!(body["system"][0]["text"], SUMMARY_SYSTEM);
    assert!(body.get("tools").is_none());
}

#[test]
fn a_summary_that_calls_a_tool_is_a_failure() {
    let error = parse_summary(TOOL_REPLY).expect_err("a tool call");

    assert_eq!(error.failure, Failure::Unfinished);
    assert!(error.detail.contains("called a tool"));
}

#[test]
fn the_cache_the_provider_read_is_told_from_its_usage() {
    let line = tokens(
        r#"{"content":[],"usage":{"input_tokens":50,"cache_read_input_tokens":900,"cache_creation_input_tokens":50,"output_tokens":5}}"#,
    ).map(|tokens| cache_line(PROVIDER, &tokens));

    assert_eq!(
        line.as_deref(),
        Some("anthropic summary read 900 of 1000 input tokens from the cache")
    );
}

#[test]
fn claude_keeps_a_request_cached_for_five_minutes() {
    let model = Anthropic::new(AnthropicConfig::new("key")).expect("client");

    assert_eq!(model.cache(), Some(Duration::from_secs(300)));
}

#[test]
fn a_picture_the_owner_sent_goes_as_an_image_block_after_the_message() {
    let (heard, files) = Files::picture_sent(heard("look"));
    let body: Value = serde_json::from_str(
        &body(
            &AnthropicConfig::new("key"),
            &request(vec![heard]),
            &files,
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    let content = &body["messages"][0]["content"];
    assert_eq!(content[0]["type"], "text");
    assert_eq!(
        content[1],
        json!({
            "type": "image",
            "source": { "type": "base64", "media_type": "image/png", "data": "AAAA" },
            "cache_control": { "type": "ephemeral" },
        })
    );
}

fn configured(model: &str) -> AnthropicConfig {
    let mut config = AnthropicConfig::new("key");
    config.model = String::from(model);
    config
}

fn every_body(config: &AnthropicConfig) -> [Value; 3] {
    let reply = sent(config, &request(vec![heard("hi")]));
    let summary =
        summary_body(config, &summary_request(), &Files::default(), Room::DEFAULT).expect("body");
    let task = task_body(config, &task_request()).expect("body");
    [
        reply,
        serde_json::from_str(&summary).expect("json"),
        serde_json::from_str(&task).expect("json"),
    ]
}

#[test]
fn a_model_with_a_server_side_fallback_is_asked_with_it_in_every_kind_of_request() {
    for body in every_body(&configured("claude-sonnet-5-6")) {
        assert_eq!(body["fallbacks"], "default");
    }
}

#[test]
fn a_haiku_model_is_asked_without_fallbacks_in_every_kind_of_request() {
    for body in every_body(&configured(DEFAULT_SUMMARY_MODEL)) {
        assert_eq!(body["model"], "claude-haiku-5-5");
        assert!(body.get("fallbacks").is_none());
    }
}

#[tokio::test]
async fn each_answered_call_counts_its_tokens_once_under_its_work() {
    let overloaded =
        r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
    let summary = r#"{"content":[{"type":"text","text":"sum"}],"stop_reason":"end_turn","usage":{"input_tokens":7,"cache_read_input_tokens":900,"cache_creation_input_tokens":40,"output_tokens":3}}"#;
    let (base_url, _requests) =
        mock::serve(vec![(529, overloaded), (200, TOOL_REPLY), (200, summary)]).await;
    let kept = Arc::new(mock::Kept::default());
    let mut config = AnthropicConfig::new("sk-test");
    config.base_url = base_url;
    config.meter = Some(Arc::clone(&kept) as Arc<dyn Meter>);
    let mut connector = Anthropic::new(config).expect("client");
    connector.retry = Retry {
        attempts: 3,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };

    connector
        .complete(request(vec![heard("hi")]))
        .await
        .expect("reply");
    connector
        .summarize(SummaryRequest {
            previous: None,
            conversation: vec![heard("hi")],
            time_zone: None,
            branch: None,
        })
        .await
        .expect("summary");

    assert_eq!(
        kept.counts(),
        vec![
            (
                String::from(DEFAULT_MODEL),
                Work::Reply,
                Tokens {
                    input: 10,
                    output: 5,
                    ..Tokens::default()
                }
            ),
            (
                String::from(DEFAULT_MODEL),
                Work::Summary,
                Tokens {
                    input: 7,
                    cache_read: 900,
                    cache_write: 40,
                    output: 3,
                }
            ),
        ]
    );
}

#[tokio::test]
async fn a_refused_call_counts_nothing() {
    let bad = r#"{"type":"error","error":{"type":"invalid_request_error","message":"no"}}"#;
    let (base_url, _requests) = mock::serve(vec![(400, bad)]).await;
    let kept = Arc::new(mock::Kept::default());
    let mut config = AnthropicConfig::new("sk-test");
    config.base_url = base_url;
    config.meter = Some(Arc::clone(&kept) as Arc<dyn Meter>);

    let _ = Anthropic::new(config)
        .expect("client")
        .complete(request(vec![heard("hi")]))
        .await;

    assert!(kept.counts().is_empty());
}

#[tokio::test]
async fn the_model_takes_the_input_limit_anthropic_describes() {
    let described = r#"{"id":"claude-sonnet-5-6","max_input_tokens":200000,"max_tokens":128000}"#;
    let (base_url, mut requests) = mock::serve(vec![(200, described)]).await;
    let model = connector(base_url);

    model.measure().await;

    let head = requests
        .recv()
        .await
        .expect("request")
        .head
        .to_ascii_lowercase();
    assert!(head.starts_with("get /v1/models/claude-sonnet-5-6 http/1.1"));
    assert_eq!(model.room(), Room::for_window(200_000, DEFAULT_MAX_TOKENS));
}

#[tokio::test]
async fn haiku_defaults_to_a_100k_window_and_stays_there_when_measured_larger() {
    let described = r#"{"id":"claude-haiku-5-5","max_input_tokens":200000,"max_tokens":64000}"#;
    let (base_url, _requests) = mock::serve(vec![(200, described)]).await;
    let mut config = configured(DEFAULT_SUMMARY_MODEL);
    config.base_url = base_url;
    let model = Anthropic::new(config).expect("client");

    assert_eq!(model.room(), Room::for_window(100_000, DEFAULT_MAX_TOKENS));

    model.measure().await;

    assert_eq!(model.room(), Room::for_window(100_000, DEFAULT_MAX_TOKENS));
}

#[test]
fn an_explicit_context_window_overrides_haikus_default() {
    let mut config = configured(DEFAULT_SUMMARY_MODEL);
    config.context_window = Some(200_000);

    assert_eq!(
        Anthropic::new(config).expect("client").room(),
        Room::for_window(200_000, DEFAULT_MAX_TOKENS)
    );
}

#[tokio::test]
async fn a_standalone_summary_respects_its_context_window_and_shrinks_on_overflow() {
    let too_long = r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 90000 tokens > 60000 maximum"}}"#;
    let (base_url, mut requests) = mock::serve(vec![(400, too_long), (200, SUMMARY_REPLY)]).await;
    let mut config = AnthropicConfig::new("sk-test");
    config.base_url = base_url;
    config.context_window = Some(130_000);
    let mut model = Anthropic::new(config).expect("client");
    model.retry = Retry {
        attempts: 3,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };

    let summary = model
        .summarize(SummaryRequest {
            previous: None,
            conversation: nine_long_messages(),
            time_zone: Some(String::from("UTC")),
            branch: None,
        })
        .await
        .expect("second try");

    assert_eq!(summary, "Open requests\n- none\n- more");
    let first = requests.recv().await.expect("first request").body;
    let second = requests.recv().await.expect("second request").body;
    assert!(!first.contains("m00"));
    assert!(first.contains("m05"));
    assert!(first.contains("m08"));
    assert!(!second.contains("m05"));
    assert!(second.contains("m08"));
    assert!(second.len() < first.len());
    assert_eq!(model.room(), Room::for_window(60_000, DEFAULT_MAX_TOKENS));
}
