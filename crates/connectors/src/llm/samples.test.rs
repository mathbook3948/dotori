use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Branch;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;

pub(crate) fn heard(text: &str) -> Entry {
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

pub(crate) fn request(conversation: Vec<Entry>) -> ModelRequest {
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
        files: dotori_core::llm::FilesHere::default(),
    }
}

pub(crate) fn task_request() -> TaskRequest {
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

pub(crate) fn said_back(answered: usize) -> Entry {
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

pub(crate) fn last_asked() -> Vec<Entry> {
    vec![heard("one"), said_back(1), heard("two")]
}

pub(crate) fn branched(kept: &str) -> SummaryRequest {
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

pub(crate) fn summary_request() -> SummaryRequest {
    SummaryRequest {
        previous: None,
        conversation: vec![heard("hi")],
        time_zone: None,
        branch: None,
    }
}

pub(crate) fn nine_long_messages() -> Vec<Entry> {
    (0..9)
        .map(|n| heard(&format!("m{n:02}{}", "가".repeat(13_000))))
        .collect()
}
