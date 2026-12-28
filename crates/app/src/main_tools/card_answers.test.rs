use std::time::Duration;
use std::time::SystemTime;

use dotori_connectors::channel::TOPIC;
use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::tool::Origin;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::Toolbox;
use dotori_core::tool::asked_from;
use dotori_core::tool::in_topic;

use super::*;
use crate::room_cards::RoomCards;
use crate::settings::Settings;

const SPOKE_MS: u64 = 4_102_444_800_000;

struct Runs;

impl Toolbox for Runs {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, _: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async { Ok(ToolOutput::from("ran")) })
    }
}

fn said_at(ms: u64) -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new("m1"),
            address: address(),
            sender: Sender {
                id: ExternalUserId::new("u"),
                name: String::from("유노"),
                role: Role::Owner,
            },
            content: Content::parse("그거 해도 돼").expect("words"),
            audience: Some(Audience::Owner),
            at: Some(SystemTime::UNIX_EPOCH + Duration::from_millis(ms)),
            host: None,
            pc: None,
        },
    }
}

fn address() -> Address {
    Address {
        channel: ChannelId::parse("app").expect("valid"),
        place: Place::new("main"),
    }
}

fn called(id: &str, tool: &'static str) -> [Entry; 2] {
    let id = ToolCallId::new(id);
    [
        Entry::Acted {
            actions: vec![Action::UseTool(ToolCall {
                id: id.clone(),
                name: tool.to_owned(),
                input: String::from("{}"),
            })],
            answered: 1,
            trace: None,
        },
        Entry::ToolReturned {
            call: id,
            result: Ok(ToolOutput::from("{}")),
        },
    ]
}

fn cards() -> CardAnswers {
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let settings: Settings = serde_json::from_value(json!({
        "mcp": [{"name": "mail", "command": "mail-mcp", "ask": "changes"}]
    }))
    .expect("settings");
    let topics = Topics::new(
        std::env::temp_dir()
            .join(format!("dotori-cards-{}", uuid::Uuid::now_v7()))
            .join("topics.sqlite3"),
    );
    CardAnswers {
        asking: Arc::new(Asking::new(
            settings.asked(),
            Arc::new(Runs),
            Arc::clone(&app),
            RoomCards::new(Arc::clone(&app)).0,
        )),
        topics,
        turn: Arc::default(),
        app,
    }
}

async fn ask(cards: &CardAnswers, topic: &str, input: &str) {
    let call = ToolCall {
        id: ToolCallId::new(input),
        name: String::from("mail__send"),
        input: json!({ "to": input }).to_string(),
    };
    in_topic(Some(topic.to_owned()), async {
        cards.asking.run(call).await
    })
    .await
    .expect("waits");
}

async fn run(
    cards: &CardAnswers,
    topic: Option<&str>,
    tool: &str,
    input: Value,
) -> Result<Value, String> {
    let owner = Some(Origin {
        address: address(),
        owner: String::from("유노"),
        audience: Some(Audience::Owner),
    });
    in_topic(
        topic.map(str::to_owned),
        asked_from(owner, cards.run(tool, &input)),
    )
    .await
    .map(|told| serde_json::from_str(&ToolOutput::from(told).text).expect("json"))
}

#[tokio::test]
async fn the_owners_words_answer_a_channels_card_from_the_default_conversation() {
    let cards = cards();
    let meta = cards.topics.add("개발", 1).expect("added");
    ask(&cards, &meta.id, "a@example.com").await;
    let mut decisions = cards.app.decisions();
    let mut conversation = vec![said_at(SPOKE_MS)];
    conversation.extend(called("t1", LIST));
    cards.turn.heard(None, &conversation);

    let listed = run(&cards, None, LIST, json!({})).await.expect("listed");
    let card = &listed["cards"][0];
    assert_eq!(card["channel"], "개발");
    assert_eq!(card["tool"], "mail__send");

    run(
        &cards,
        None,
        ANSWER,
        json!({ "card": card["card"], "allow": true }),
    )
    .await
    .expect("answered");
    let decision = decisions.recv().await.expect("a decision");
    assert_eq!(decision.id.to_string(), card["card"].as_str().expect("id"));
    assert!(decision.ok && !decision.app_wide);
}

#[tokio::test]
async fn a_card_is_not_answered_by_words_from_before_it_or_after_another_tool() {
    let cards = cards();
    ask(&cards, "dev", "a@example.com").await;
    let id = cards.asking.waiting_cards()[0].id.to_string();
    let answer = json!({ "card": id, "allow": true });

    assert!(run(&cards, None, ANSWER, answer.clone()).await.is_err());

    cards.turn.heard(None, &[said_at(1)]);
    let early = run(&cards, None, ANSWER, answer.clone()).await;
    assert!(early.is_err_and(|why| why.contains("after the owner's last message")));

    let mut conversation = vec![said_at(SPOKE_MS)];
    conversation.extend(called("t1", "read_topic"));
    cards.turn.heard(None, &conversation);
    let late = run(&cards, None, ANSWER, answer).await;
    assert!(late.is_err_and(|why| why.contains("before any other tool")));
    assert_eq!(cards.asking.waiting_cards().len(), 1);
}

#[tokio::test]
async fn a_card_is_not_answered_once_another_channel_has_spoken_since() {
    let cards = cards();
    ask(&cards, "dev", "a@example.com").await;
    let id = cards.asking.waiting_cards()[0].id.to_string();
    let mut from_topic = said_at(SPOKE_MS);
    if let Entry::Heard { message, .. } = &mut from_topic {
        message.address.channel = ChannelId::parse(TOPIC).expect("valid");
        message.sender.role = Role::Dotori;
    }
    let answer = json!({ "card": id, "allow": true });

    cards.turn.heard(None, &[said_at(SPOKE_MS), from_topic]);

    assert!(run(&cards, None, ANSWER, answer).await.is_err());
    assert_eq!(cards.asking.waiting_cards().len(), 1);
}

#[tokio::test]
async fn a_channel_sees_only_its_own_cards() {
    let cards = cards();
    ask(&cards, "dev", "a@example.com").await;
    ask(&cards, "home", "b@example.com").await;

    let all = run(&cards, None, LIST, json!({})).await.expect("listed");
    let own = run(&cards, Some("home"), LIST, json!({}))
        .await
        .expect("listed");

    assert_eq!(all["cards"].as_array().map(Vec::len), Some(2));
    assert_eq!(own["cards"].as_array().map(Vec::len), Some(1));
    assert_eq!(own["cards"][0]["channel"], "home");
}

#[tokio::test]
async fn cards_stay_out_of_a_room_others_read() {
    let cards = cards();
    assert!(cards.run(LIST, &json!({})).await.is_err());
}
