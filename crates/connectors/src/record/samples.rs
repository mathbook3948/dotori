use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_core::conversation::Action;
use dotori_core::conversation::AskedCard;
use dotori_core::conversation::CardStep;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Failure;
use dotori_core::llm::ModelTrace;
use dotori_core::message::Address;
use dotori_core::message::Attachment;
use dotori_core::message::Audience;
use dotori_core::message::CHECK_IN;
use dotori_core::message::Content;
use dotori_core::message::ImageFormat;
use dotori_core::message::Message;
use dotori_core::message::Missed;
use dotori_core::message::OwnerSaid;
use dotori_core::message::Place;
use dotori_core::message::Quote;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::message::Speaker;
use dotori_core::record::Record;
use dotori_core::sub_session::Ran;
use dotori_core::sub_session::ResultFile;
use dotori_core::sub_session::ResultFiles;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::Origin;
use dotori_core::tool::Running;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;

pub(crate) fn record(mut entry: Entry) -> Record {
    let at = UNIX_EPOCH + Duration::from_millis(1_700_000_000_123);
    if let Entry::Heard { message, .. } = &mut entry {
        message.at = Some(at);
    }
    Record {
        at,
        topic: None,
        entry,
    }
}

fn spec() -> SubSessionSpec {
    SubSessionSpec {
        id: String::from("0192f0c8-0000-7000-8000-0000000000aa"),
        title: String::from("Build"),
        brief: String::from("Build \"it\"\nnow."),
        folder: Some(String::from("/home/me/project")),
        provider: Some(String::from("0192f0c8-0000-7000-8000-000000000001")),
        pc: Some(String::from("work-pc-key")),
        job: Some(String::from("0192f0c8-0000-7000-8000-000000000099")),
        session: Some(String::from("sess-prev")),
        topic: None,
        files: Vec::new(),
    }
}

pub(crate) fn every_entry() -> Vec<Entry> {
    vec![
        Entry::Heard {
            thread: ThreadRef::new(4),
            message: Message {
                id: ExternalMessageId::new("m1"),
                address: Address {
                    channel: ChannelId::parse("slack").expect("valid"),
                    place: Place::new("C1/123.4"),
                },
                sender: Sender {
                    id: ExternalUserId::new("U1"),
                    name: String::from("소라"),
                    role: Role::Owner,
                },
                content: Content::received(
                    "안녕\n둘째 줄",
                    Vec::new(),
                    vec![Missed {
                        name: String::from("big.mov"),
                        size: Some(30 << 20),
                        reason: String::from("Telegram lets bots fetch files only up to 20 MB"),
                    }],
                )
                .expect("non-empty")
                .quoting(Some(Quote::new(
                    Speaker::Assistant,
                    "내일 9시에 \"회의\"가 있어요",
                    Some(UNIX_EPOCH + Duration::from_millis(1_699_999_999_000)),
                ))),
                audience: Some(Audience::People {
                    some: vec![String::from("민아")],
                    total: 3,
                }),
                at: None,
                host: Some(String::from("집")),
                pc: Some(String::from("회사")),
            },
        },
        Entry::Heard {
            thread: ThreadRef::new(5),
            message: Message {
                id: ExternalMessageId::new("topic-1-h1"),
                address: Address {
                    channel: ChannelId::parse(crate::channel::TOPIC).expect("valid"),
                    place: Place::new("req:default:dev:1"),
                },
                sender: Sender {
                    id: ExternalUserId::new("topic"),
                    name: String::from("topic:dotori"),
                    role: Role::Dotori,
                },
                content: Content::parse("로그인 버그 고치기")
                    .expect("non-empty")
                    .passing_on(vec![OwnerSaid {
                        channel: ChannelId::parse("app").expect("valid"),
                        message: ExternalMessageId::new("m0"),
                        text: String::from("개발에 넘겨 줘"),
                        at: Some(UNIX_EPOCH + Duration::from_millis(1_699_999_999_000)),
                    }]),
                audience: Some(Audience::Owner),
                at: None,
                host: None,
                pc: None,
            },
        },
        Entry::Heard {
            thread: ThreadRef::new(6),
            message: Message {
                id: ExternalMessageId::new("check-in-1700000000000"),
                address: Address {
                    channel: ChannelId::parse(CHECK_IN).expect("valid"),
                    place: Place::new(CHECK_IN),
                },
                sender: Sender {
                    id: ExternalUserId::new(CHECK_IN),
                    name: String::from(CHECK_IN),
                    role: Role::CheckIn,
                },
                content: Content::parse("See whether anything needs looking after.")
                    .expect("non-empty"),
                audience: Some(Audience::Owner),
                at: None,
                host: None,
                pc: None,
            },
        },
        Entry::Acted {
            actions: vec![
                Action::Say {
                    thread: ThreadRef::new(4),
                    content: Content::parse("hi").expect("non-empty"),
                    privately: false,
                },
                Action::Say {
                    thread: ThreadRef::new(4),
                    content: Content::parse("just for you").expect("non-empty"),
                    privately: true,
                },
                Action::Say {
                    thread: ThreadRef::new(4),
                    content: Content::with_attachments(
                        "",
                        vec![Attachment {
                            path: String::from("/home/me/report.pdf"),
                            size: 2048,
                            modified_ms: 1_700_000_000_000,
                            image: None,
                            pc: None,
                        }],
                    )
                    .expect("a file"),
                    privately: false,
                },
                Action::UseTool(ToolCall {
                    id: ToolCallId::new("toolu_1"),
                    name: String::from("read_file"),
                    input: String::from(r#"{"path":"a"}"#),
                }),
                Action::Delegate(spec()),
            ],
            answered: 1,
            trace: Some(ModelTrace {
                provider: String::from("anthropic"),
                data: String::from(r#"{"raw":[]}"#),
            }),
            more: true,
        },
        Entry::ToolReturned {
            call: ToolCallId::new("toolu_1"),
            result: Ok(ToolOutput::from("contents")),
        },
        Entry::ToolReturned {
            call: ToolCallId::new("toolu_3"),
            result: Ok(ToolOutput {
                text: String::from("a picture of the window"),
                attachments: vec![Attachment {
                    path: String::from("/work/attachments/window.png"),
                    size: 1024,
                    modified_ms: 1_700_000_000_000,
                    image: Some(ImageFormat::Png),
                    pc: None,
                }],
                waits_for_owner: false,
                next: None,
                running: None,
            }),
        },
        Entry::ToolReturned {
            call: ToolCallId::new("toolu_4"),
            result: Ok(ToolOutput {
                text: String::from("a card asks the owner"),
                attachments: Vec::new(),
                waits_for_owner: true,
                next: Some(String::from("Do not mention the card.")),
                running: None,
            }),
        },
        Entry::ToolReturned {
            call: ToolCallId::new("toolu_5"),
            result: Ok(ToolOutput {
                running: Some(Running {
                    id: String::from("c1"),
                    pc: Some(String::from("work-pc-key")),
                }),
                ..ToolOutput::from("the command still runs")
            }),
        },
        Entry::ToolReturned {
            call: ToolCallId::new("toolu_2"),
            result: Err(ToolError::new(String::from("denied"))),
        },
        Entry::SubSessionReturned {
            spec: spec(),
            outcome: SubSessionOutcome::Finished(String::from("done")),
            session: Some(String::from("sess-next")),
            files: ResultFiles {
                kept: vec![ResultFile {
                    name: String::from("screen.png"),
                    size: 2048,
                }],
                missed: vec![Missed {
                    name: String::from("build.zip"),
                    size: Some(3 << 30),
                    reason: String::from("a job gives back at most 1 GB of files"),
                }],
            },
            ran: Some(Ran {
                pc: String::from("work"),
                agent: String::from("claude-code"),
                provider: String::from("Claude Code"),
                model: Some(String::from("sonnet")),
            }),
        },
        Entry::SubSessionReturned {
            spec: spec(),
            outcome: SubSessionOutcome::Failed(String::from("broke")),
            session: None,
            files: ResultFiles::default(),
            ran: None,
        },
        Entry::SubSessionReturned {
            spec: spec(),
            outcome: SubSessionOutcome::Stopped(String::from("stopped")),
            session: None,
            files: ResultFiles::default(),
            ran: None,
        },
        Entry::SubSessionReturned {
            spec: spec(),
            outcome: SubSessionOutcome::NoModel(String::from("no such model")),
            session: None,
            files: ResultFiles::default(),
            ran: None,
        },
        Entry::SubSessionReturned {
            spec: spec(),
            outcome: SubSessionOutcome::Limited {
                why: String::from("used up"),
                resets: Some(1_700_000_600_000),
            },
            session: Some(String::from("sess-next")),
            files: ResultFiles::default(),
            ran: None,
        },
        Entry::SubSessionReturned {
            spec: spec(),
            outcome: SubSessionOutcome::Limited {
                why: String::from("used up"),
                resets: None,
            },
            session: None,
            files: ResultFiles::default(),
            ran: None,
        },
        Entry::Refused(Action::Say {
            thread: ThreadRef::new(9),
            content: Content::parse("lost").expect("non-empty"),
            privately: false,
        }),
        Entry::DeliveryFailed {
            thread: ThreadRef::new(4),
            text: String::from("hi"),
            detail: String::from("offline"),
        },
        Entry::ModelFailed {
            failure: Failure::Busy,
            detail: String::from("overloaded"),
        },
        Entry::ModelFailed {
            failure: Failure::NoAgent,
            detail: String::from("codex is not on this PC"),
        },
        Entry::ChannelEnded {
            channel: ChannelId::parse("slack").expect("valid"),
            detail: None,
        },
        Entry::Unsent {
            text: String::from("."),
        },
        Entry::Summarized {
            kept: MessageRef {
                channel: ChannelId::parse("slack").expect("valid"),
                id: ExternalMessageId::new("m1"),
            },
            text: String::from("요약 \"글\"\n둘째 줄"),
        },
        Entry::Card(CardStep::Asked(AskedCard {
            card: 71,
            call: ToolCall {
                id: ToolCallId::new("toolu_4"),
                name: String::from("mail__send"),
                input: String::from(r#"{"to":"a@example.com"}"#),
            },
            by: String::from("tools"),
            with: Some(String::from("m1")),
            to: Some(String::from("0f")),
            origin: Some(Origin {
                address: Address {
                    channel: ChannelId::parse("slack").expect("valid"),
                    place: Place::new("C1"),
                },
                owner: String::from("Kim"),
                audience: Some(Audience::Owner),
            }),
            pc: Some(String::from("work-pc-key")),
            runs_on: Some(String::from("work")),
        })),
        Entry::Card(CardStep::Posted {
            card: 71,
            channel: ChannelId::parse("slack").expect("valid"),
            room: String::from("D1"),
            message: String::from("1700.1"),
            tag: String::from("00ff"),
            answers: true,
        }),
        Entry::Card(CardStep::Answered {
            card: 71,
            ok: true,
            app_wide: true,
        }),
        Entry::Card(CardStep::Done {
            card: 71,
            text: String::from("sent"),
        }),
        Entry::Card(CardStep::Passed {
            card: 71,
            to: String::from("home-pc-key"),
        }),
        Entry::Recalled {
            message: MessageRef {
                channel: ChannelId::parse("slack").expect("valid"),
                id: ExternalMessageId::new("m1"),
            },
            facts: vec![String::from("f1"), String::from("f2")],
        },
        Entry::Recalled {
            message: MessageRef {
                channel: ChannelId::parse("slack").expect("valid"),
                id: ExternalMessageId::new("m2"),
            },
            facts: Vec::new(),
        },
        Entry::SubSessionAway {
            spec: SubSessionSpec {
                id: String::from("0192f0c8-0000-7000-8000-0000000000aa"),
                title: String::from("Build"),
                brief: String::from("Build it."),
                provider: Some(String::from("0192f0c8-0000-7000-8000-000000000001")),
                pc: Some(String::from("work-pc-key")),
                ..SubSessionSpec::default()
            },
            pc: String::from("work"),
        },
    ]
}

pub(crate) fn shown(records: &[Record]) -> Vec<String> {
    records
        .iter()
        .map(|record| format!("{:?} {:?}", record.at, record.entry))
        .collect()
}
