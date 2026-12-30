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
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;

use super::*;
use crate::llm::BRANCH_SUMMARY;
use crate::llm::files::Files;
use crate::llm::mock;

const TOOL_REPLY: &str = r#"{"id":"resp_1","object":"response","status":"completed","output":[{"type":"reasoning","id":"rs_1","summary":[],"encrypted_content":"gAAA"},{"type":"function_call","id":"fc_1","call_id":"call_1","name":"say","arguments":"{\"thread\":0,\"text\":\"hello\",\"done\":true}","status":"completed"},{"type":"function_call","id":"fc_2","call_id":"call_2","name":"read_file","arguments":"{\"path\":\"a.txt\"}","status":"completed"}]}"#;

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

fn config() -> OpenAiConfig {
    OpenAiConfig::new(Secret::new(String::from("sk-test")), "gpt")
}

fn connector(base_url: &str) -> OpenAi {
    let mut config = config();
    config.base_url = format!("{base_url}/v1");
    let mut connector = OpenAi::new(config).expect("client");
    connector.retry = Retry {
        attempts: 1,
        first_wait: Duration::from_millis(10),
        max_wait: Duration::from_millis(10),
    };
    connector
}

fn room(config: &OpenAiConfig) -> Room {
    OpenAi::new(config.clone()).expect("client").room()
}

fn sent(config: &OpenAiConfig, request: &ModelRequest) -> Value {
    serde_json::from_str(&body(config, request, &Files::default(), room(config)).expect("body"))
        .expect("json")
}

#[test]
fn the_request_carries_the_instructions_flat_function_tools_and_stores_nothing() {
    let body = sent(&config(), &request(vec![heard("hi")]));

    assert_eq!(body["model"], "gpt");
    assert_eq!(
        body["input"][0],
        json!({ "role": "developer", "content": DEFAULT_SYSTEM }),
        "newer models never cache what the instructions field holds"
    );
    assert!(body.get("instructions").is_none());
    assert_eq!(body["prompt_cache_key"], CACHE_KEY);
    assert_eq!(body["store"], false);
    assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
    assert_eq!(body["parallel_tool_calls"], true);
    assert!(body.get("max_output_tokens").is_none());
    assert!(body.get("reasoning").is_none());
    assert_eq!(body["input"][1]["role"], "user");
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["name"], "say");
    assert_eq!(body["tools"][1]["parameters"]["type"], "object");
}

#[test]
fn effort_is_sent_only_when_set_and_only_for_chat_and_branched_summaries() {
    let mut config = config();
    config.effort = Some(String::from("low"));

    let chat = sent(&config, &request(vec![heard("hi")]));
    assert_eq!(chat["reasoning"], json!({ "effort": "low" }));

    let branched_summary: Value = serde_json::from_str(
        &summary_body(&config, &branched("two"), &Files::default(), Room::DEFAULT).expect("body"),
    )
    .expect("json");
    assert_eq!(branched_summary["reasoning"], json!({ "effort": "low" }));

    let standalone_summary: Value = serde_json::from_str(
        &summary_body(&config, &branched("gone"), &Files::default(), Room::DEFAULT).expect("body"),
    )
    .expect("json");
    assert!(standalone_summary.get("reasoning").is_none());

    let task: Value =
        serde_json::from_str(&task_body(&config, &task_request()).expect("body")).expect("json");
    assert!(task.get("reasoning").is_none());

    config.effort = Some(String::from("   "));
    assert!(
        sent(&config, &request(vec![heard("hi")]))
            .get("reasoning")
            .is_none()
    );
}

#[test]
fn a_reply_limit_is_sent_as_max_output_tokens() {
    let mut config = config();
    config.max_tokens = Some(900);

    assert_eq!(
        sent(&config, &request(vec![heard("hi")]))["max_output_tokens"],
        900
    );
}

#[test]
fn a_reply_is_replayed_as_it_came_and_answered_by_call_outputs() {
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

    let input = body["input"].as_array().expect("input");
    let original: Value = serde_json::from_str(TOOL_REPLY).expect("json");
    assert_eq!(
        input[2..5],
        original["output"].as_array().expect("output")[..]
    );
    assert_eq!(input[5]["type"], "function_call_output");
    assert_eq!(input[5]["call_id"], "call_1");
    assert_eq!(input[6]["call_id"], "call_2");
    assert_eq!(
        input[6]["output"],
        "<tool_output from=\"read_file\">\ncontents\n</tool_output>"
    );
    assert_eq!(input[7]["role"], "user");
    assert_eq!(input.len(), 8);
}

#[test]
fn a_reply_from_another_provider_is_written_as_function_calls() {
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

    let call = &body["input"][2];
    assert_eq!(call["type"], "function_call");
    assert_eq!(call["call_id"], "call_1_0");
    assert_eq!(call["name"], "say");
    let arguments: Value =
        serde_json::from_str(call["arguments"].as_str().expect("text")).expect("json");
    assert_eq!(arguments["text"], "hello");
    assert_eq!(body["input"][3]["type"], "function_call_output");
}

#[test]
fn a_failed_tool_says_so_in_its_output() {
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
        body["input"][3]["output"],
        "Error: <tool_output from=\"read_file\">\nno such file\n</tool_output>"
    );
}

#[test]
fn a_cut_off_filtered_or_failed_reply_is_a_failure() {
    let cut = r#"{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"output":[]}"#;
    let filtered =
        r#"{"status":"incomplete","incomplete_details":{"reason":"content_filter"},"output":[]}"#;
    let failed = r#"{"status":"failed","output":[]}"#;

    assert!(parse(cut).expect_err("cut").detail.contains("token limit"));
    assert!(
        parse(filtered)
            .expect_err("filtered")
            .detail
            .contains("declined")
    );
    assert!(
        parse(failed)
            .expect_err("failed")
            .detail
            .contains("could not finish")
    );
    for text in [cut, filtered, failed] {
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
fn text_or_a_refusal_with_no_call_is_unsent() {
    let text = r#"{"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":" It stays. "},{"type":"refusal","refusal":"Not that."}]}]}"#;
    let with_call = r#"{"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Looking."}]},{"type":"function_call","call_id":"c","name":"read_file","arguments":""}]}"#;

    assert_eq!(
        parse(text).expect("parsed").unsent.as_deref(),
        Some("It stays.\n\nNot that.")
    );
    let reply = parse(with_call).expect("parsed");
    assert_eq!(reply.unsent, None);
    match reply.actions.as_slice() {
        [Action::UseTool(call)] => assert_eq!(call.input, "{}"),
        other => panic!("unexpected actions {other:?}"),
    }
}

#[tokio::test]
async fn complete_posts_to_responses_with_the_bearer_key() {
    let (base_url, mut requests) = mock::serve(vec![(200, TOOL_REPLY)]).await;

    let reply = connector(&base_url)
        .complete(request(vec![heard("hi")]))
        .await
        .expect("reply");

    assert_eq!(reply.actions.len(), 2);
    let captured = requests.recv().await.expect("request");
    let head = captured.head.to_ascii_lowercase();
    assert!(head.starts_with("post /v1/responses http/1.1"));
    assert!(head.contains("authorization: bearer sk-test"));
}

#[tokio::test]
async fn the_models_that_write_text_are_listed_with_the_bearer_key_and_sorted_by_name() {
    let (base_url, mut requests) = mock::serve(vec![(
        200,
        r#"{"data":[{"id":"gpt-b"},{"id":"text-embedding-3-small"},{"id":"gpt-a"},{"id":"tts-1"}]}"#,
    )])
    .await;

    let models = connector(&base_url).models().await.expect("models");

    assert_eq!(models, ["gpt-a", "gpt-b"]);
    let head = requests
        .recv()
        .await
        .expect("request")
        .head
        .to_ascii_lowercase();
    assert!(head.starts_with("get /v1/models http/1.1"));
    assert!(head.contains("authorization: bearer sk-test"));
}

const SUMMARY_REPLY: &str = r#"{"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"  Open requests\n- none  "}]}]}"#;

fn summary_request() -> SummaryRequest {
    SummaryRequest {
        previous: None,
        conversation: vec![heard("hi")],
        time_zone: None,
        branch: None,
    }
}

#[test]
fn the_summary_request_has_its_own_instructions_and_one_user_message_without_tools() {
    let mut config = config();
    config.max_tokens = Some(900);

    let body: Value = serde_json::from_str(
        &summary_body(
            &config,
            &summary_request(),
            &Files::default(),
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    assert_eq!(body["input"][0]["content"], SUMMARY_SYSTEM);
    let input = body["input"].as_array().expect("input");
    assert_eq!(input.len(), 2);
    assert_eq!(input[1]["role"], "user");
    assert!(
        input[1]["content"]
            .as_str()
            .expect("text")
            .starts_with("<conversation>\n")
    );
    assert_eq!(body["max_output_tokens"], 900);
    assert_eq!(body["store"], false);
    assert!(body.get("tools").is_none());
}

#[tokio::test]
async fn a_summary_is_the_text_trimmed_and_an_empty_one_fails() {
    let empty = r#"{"status":"completed","output":[{"type":"reasoning","summary":[]}]}"#;
    let (base_url, mut requests) = mock::serve(vec![(200, SUMMARY_REPLY), (200, empty)]).await;
    let connector = connector(&base_url);

    let summary = connector.summarize(summary_request()).await;
    let missing = connector.summarize(summary_request()).await;

    assert_eq!(summary.expect("summary"), "Open requests\n- none");
    assert!(missing.expect_err("empty").detail.contains("empty summary"));
    let head = requests
        .recv()
        .await
        .expect("request")
        .head
        .to_ascii_lowercase();
    assert!(head.starts_with("post /v1/responses http/1.1"));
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
fn a_task_request_has_its_own_instructions_and_forces_its_one_tool() {
    let body: Value =
        serde_json::from_str(&task_body(&config(), &task_request()).expect("body")).expect("json");

    assert_eq!(body["input"][0]["content"], "Find the facts.");
    assert_eq!(
        body["input"][1]["content"],
        "<conversation>hi</conversation>"
    );
    assert_eq!(body["tools"].as_array().expect("tools").len(), 1);
    assert_eq!(body["tools"][0]["name"], "add_facts");
    assert_eq!(
        body["tool_choice"],
        json!({ "type": "function", "name": "add_facts" })
    );
}

#[tokio::test]
async fn a_task_answers_with_the_arguments_of_its_function_call() {
    let reply = r#"{"status":"completed","output":[{"type":"function_call","call_id":"c","name":"add_facts","arguments":"{\"facts\":[]}"}]}"#;
    let none = r#"{"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"no"}]}]}"#;
    let (base_url, _requests) = mock::serve(vec![(200, reply), (200, none)]).await;
    let connector = connector(&base_url);

    let answer = connector.task(task_request()).await.expect("answer");
    let missing = connector.task(task_request()).await.expect_err("no call");

    assert_eq!(answer, r#"{"facts":[]}"#);
    assert!(missing.detail.contains("did not call `add_facts`"));
}

#[test]
fn the_model_reports_the_room_its_context_window_leaves() {
    let mut config = config();
    assert_eq!(
        OpenAi::new(config.clone()).expect("client").room(),
        Room::DEFAULT
    );

    config.context_window = Some(400_000);
    assert_eq!(
        OpenAi::new(config.clone()).expect("client").room(),
        Room::for_window(400_000, 16_000)
    );

    config.max_tokens = Some(8_000);
    assert_eq!(
        OpenAi::new(config).expect("client").room(),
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
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    for field in [
        "model",
        "prompt_cache_key",
        "tools",
        "parallel_tool_calls",
        "include",
        "store",
    ] {
        assert_eq!(branch[field], main[field], "{field}");
    }
    let (main, branch) = (
        main["input"].as_array().expect("input"),
        branch["input"].as_array().expect("input"),
    );
    assert_eq!(branch[..main.len()], main[..]);
    let ask = branch.last().expect("an item");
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
            Room::DEFAULT,
        )
        .expect("body"),
    )
    .expect("json");

    assert_eq!(body["input"][0]["content"], SUMMARY_SYSTEM);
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
        r#"{"status":"completed","output":[],"usage":{"input_tokens":1000,"input_tokens_details":{"cached_tokens":896}}}"#,
    ).map(|tokens| cache_line(PROVIDER, &tokens));

    assert_eq!(
        line.as_deref(),
        Some("openai summary read 896 of 1000 input tokens from the cache")
    );
}

#[test]
fn openai_keeps_a_request_cached_for_thirty_minutes() {
    assert_eq!(
        connector("http://localhost").cache(),
        Some(Duration::from_secs(1800))
    );
}

#[test]
fn a_picture_the_owner_sent_goes_as_an_input_image_after_the_message() {
    let (heard, files) = Files::picture_sent(heard("look"));
    let body: Value = serde_json::from_str(
        &body(&config(), &request(vec![heard]), &files, Room::DEFAULT).expect("body"),
    )
    .expect("json");

    let content = &body["input"][1]["content"];
    assert_eq!(content[0]["type"], "input_text");
    assert!(content[0]["text"].as_str().expect("text").contains("look"));
    assert_eq!(
        content[1],
        json!({ "type": "input_image", "image_url": "data:image/png;base64,AAAA" })
    );
}

#[test]
fn the_cached_input_is_counted_apart_from_the_fresh_input() {
    let tokens = tokens(
        r#"{"output":[],"usage":{"input_tokens":1000,"input_tokens_details":{"cached_tokens":900,"cache_write_tokens":60},"output_tokens":20}}"#,
    );

    assert_eq!(
        tokens,
        Some(Tokens {
            input: 40,
            cache_read: 900,
            cache_write: 60,
            output: 20,
        })
    );
}

#[tokio::test]
async fn a_task_counts_its_tokens_as_a_task() {
    let reply = r#"{"status":"completed","output":[{"type":"function_call","id":"fc_1","call_id":"call_1","name":"add_facts","arguments":"{\"facts\":[]}","status":"completed"}],"usage":{"input_tokens":30,"output_tokens":4}}"#;
    let (base_url, _requests) = mock::serve(vec![(200, reply)]).await;
    let kept = Arc::new(mock::Kept::default());
    let mut config = config();
    config.base_url = format!("{base_url}/v1");
    config.meter = Some(Arc::clone(&kept) as Arc<dyn Meter>);
    let model = config.model.clone();

    OpenAi::new(config)
        .expect("client")
        .task(task_request())
        .await
        .expect("answer");

    assert_eq!(
        kept.counts(),
        vec![(
            model,
            Work::Task,
            Tokens {
                input: 30,
                output: 4,
                ..Tokens::default()
            }
        )]
    );
}
