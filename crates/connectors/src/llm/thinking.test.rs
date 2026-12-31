//! The thinking of a reply goes back with it in the next request, whichever provider wrote it, as
//! the server gets it.

use std::sync::Arc;

use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Meter;
use dotori_core::llm::Model;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::Tokens;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::json;

use crate::llm::anthropic::Anthropic;
use crate::llm::anthropic::AnthropicConfig;
use crate::llm::mock;
use crate::llm::openai::OpenAi;
use crate::llm::openai::OpenAiConfig;
use crate::llm::openai_compatible::OpenAiCompatible;
use crate::llm::openai_compatible::OpenAiCompatibleConfig;

const GEMINI: &str = r#"{"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"read_file","arguments":"{}"},"extra_content":{"google":{"thought_signature":"c2ln"}}}]},"finish_reason":"tool_calls"}]}"#;
const CALL: &str = "call_1";
const ANTHROPIC: &str = r#"{"content":[{"type":"thinking","thinking":"the first file is enough","signature":"sig"},{"type":"tool_use","id":"call_1","name":"read_file","input":{}}],"stop_reason":"tool_use"}"#;
const OPENAI: &str = r#"{"status":"completed","output":[{"type":"reasoning","id":"rs_1","summary":[],"encrypted_content":"gAAA"},{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":"{}","status":"completed"}]}"#;
const DEEPSEEK: &str = r#"{"choices":[{"message":{"role":"assistant","content":null,"reasoning_content":"the first file is enough","tool_calls":[{"id":"call_1","type":"function","function":{"name":"read_file","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}"#;

fn heard() -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new("one"),
            address: Address {
                channel: ChannelId::parse("app").expect("valid"),
                place: Place::new("main"),
            },
            sender: Sender {
                id: ExternalUserId::new("me"),
                name: String::from("Me"),
                role: Role::Owner,
            },
            content: Content::parse("read it").expect("words"),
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
        files: dotori_core::llm::FilesHere::default(),
    }
}

async fn next_request(answer: &'static str, connect: impl FnOnce(&str) -> Box<dyn Model>) -> Value {
    let (url, mut requests) = mock::serve(vec![(200, answer), (200, answer)]).await;
    let model = connect(&url);
    let reply = model
        .complete(request(vec![heard()]))
        .await
        .expect("first reply");
    let conversation = vec![
        heard(),
        Entry::Acted {
            actions: reply.actions,
            answered: 1,
            trace: reply.trace,
            more: false,
        },
        Entry::ToolReturned {
            call: ToolCallId::new(CALL),
            result: Ok(ToolOutput::from("contents")),
        },
    ];
    model
        .complete(request(conversation))
        .await
        .expect("second reply");
    requests.recv().await.expect("first request");
    let second = requests.recv().await.expect("second request");
    serde_json::from_str(&second.body).expect("json")
}

#[tokio::test]
async fn anthropic_gets_the_thinking_of_the_last_step_back() {
    let sent = next_request(ANTHROPIC, |url| {
        let mut config = AnthropicConfig::new("key");
        config.base_url = String::from(url);
        Box::new(Anthropic::new(config).expect("client"))
    })
    .await;

    assert_eq!(
        sent["messages"][1]["content"][0],
        json!({ "type": "thinking", "thinking": "the first file is enough", "signature": "sig" })
    );
}

#[tokio::test]
async fn openai_gets_the_thinking_of_the_last_step_back() {
    let sent = next_request(OPENAI, |url| {
        let mut config = OpenAiConfig::new("key", "gpt");
        config.base_url = String::from(url);
        Box::new(OpenAi::new(config).expect("client"))
    })
    .await;

    assert_eq!(sent["include"], json!(["reasoning.encrypted_content"]));
    assert_eq!(sent["input"][2]["type"], "reasoning");
    assert_eq!(sent["input"][2]["encrypted_content"], "gAAA");
}

#[tokio::test]
async fn an_openai_compatible_server_gets_the_thinking_of_the_last_step_back() {
    let sent = next_request(DEEPSEEK, |url| {
        let mut config = OpenAiCompatibleConfig::new(url, "deepseek");
        config.api_key = Some(Secret::new(String::from("key")));
        Box::new(OpenAiCompatible::new(config).expect("client"))
    })
    .await;

    let reply = &sent["messages"][2];
    assert_eq!(reply["role"], "assistant");
    assert_eq!(reply["tool_calls"][0]["id"], CALL);
    assert_eq!(reply["reasoning_content"], "the first file is enough");
}

#[tokio::test]
async fn gemini_s_own_compatible_server_gets_the_signature_of_its_call_back() {
    let sent = next_request(GEMINI, |url| {
        let mut config = OpenAiCompatibleConfig::new(url, "gemini");
        config.api_key = Some(Secret::new(String::from("key")));
        Box::new(OpenAiCompatible::new(config).expect("client"))
    })
    .await;

    assert_eq!(
        sent["messages"][2]["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
        "c2ln"
    );
}

#[tokio::test]
async fn what_each_provider_read_from_its_cache_and_wrote_to_it_is_counted_apart() {
    const ANTHROPIC: &str = r#"{"content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":40,"cache_read_input_tokens":900,"cache_creation_input_tokens":60,"output_tokens":5}}"#;
    const OPENAI: &str = r#"{"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"ok"}]}],"usage":{"input_tokens":1000,"input_tokens_details":{"cached_tokens":900,"cache_write_tokens":60},"output_tokens":5}}"#;
    const COMPATIBLE: &str = r#"{"choices":[{"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1000,"prompt_tokens_details":{"cached_tokens":900,"cache_write_tokens":60},"completion_tokens":5}}"#;
    let expected = Tokens {
        input: 40,
        cache_read: 900,
        cache_write: 60,
        output: 5,
    };
    for answer in [ANTHROPIC, OPENAI, COMPATIBLE] {
        let (url, _requests) = mock::serve(vec![(200, answer)]).await;
        let kept = Arc::new(mock::Kept::default());
        let meter = Some(Arc::clone(&kept) as Arc<dyn Meter>);
        let model: Box<dyn Model> = if answer == ANTHROPIC {
            let mut config = AnthropicConfig::new("key");
            config.base_url = url;
            config.meter = meter;
            Box::new(Anthropic::new(config).expect("client"))
        } else if answer == OPENAI {
            let mut config = OpenAiConfig::new("key", "gpt");
            config.base_url = url;
            config.meter = meter;
            Box::new(OpenAi::new(config).expect("client"))
        } else {
            let mut config = OpenAiCompatibleConfig::new(url, "model");
            config.meter = meter;
            Box::new(OpenAiCompatible::new(config).expect("client"))
        };
        model
            .complete(request(vec![heard()]))
            .await
            .expect("a reply");
        assert!(model.cache().is_some());
        let counts: Vec<Tokens> = kept.counts().into_iter().map(|count| count.2).collect();
        assert_eq!(counts, [expected], "{answer}");
    }
}
