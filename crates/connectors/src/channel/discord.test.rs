use std::collections::HashSet;
use std::time::Duration;

use dotori_core::channel::InboxClosedError;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_link::room::RoomName;
use dotori_link::room::Thread;
use futures_util::SinkExt;
use futures_util::StreamExt;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use crate::channel::card;
use crate::channel::card::Card;
use crate::channel::card::Cards;
use crate::channel::card::Posted;
use crate::channel::earlier::Earlier;
use crate::channel::earlier::Told;
use crate::channel::earlier::ago;
use crate::channel::link;
use crate::channel::room::Rooms;
use crate::channel::room::Speaker;
use crate::llm::mock;

use super::gateway::CONTENT_INTENT;
use super::gateway::INTENTS;
use super::messages::Bot;
use super::messages::DISCORD_EPOCH_MS;
use super::messages::PIECE;
use super::messages::ROW;
use super::messages::ROWS;
use super::messages::Sent;
use super::messages::card_message;
use super::messages::clicked;
use super::messages::read;
use super::messages::spoken;
use super::rooms::SOME_OF_SERVER;
use super::rooms::everyone_sees;
use super::rooms::server_rooms;
use super::*;

fn only_owner(owner: &str) -> String {
    format!("이 버튼은 {owner} 님만 누를 수 있어요")
}

const WAIT: Duration = Duration::from_secs(5);
const OWNER: &str = "111";
const BOT: &str = "999";

struct Collect(mpsc::UnboundedSender<Incoming>);

impl Inbox for Collect {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let _ = self.0.send(incoming);
        Box::pin(async { Ok(()) })
    }
}

fn bot() -> Bot {
    Bot {
        id: String::from(BOT),
        roles: HashSet::from([String::from("888")]),
    }
}

fn message(author: &str, guild: Option<&str>, content: &str) -> Value {
    let mut message = json!({
        "id": "500",
        "channel_id": "300",
        "type": 0,
        "content": content,
        "author": { "id": author, "username": "sora", "global_name": "Sora" },
        "mentions": [],
    });
    if let Some(guild) = guild {
        message["guild_id"] = json!(guild);
    }
    message
}

async fn gateway(
    frames: Vec<Value>,
    close: Option<u16>,
) -> (String, mpsc::UnboundedReceiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("has address");
    let (heard_tx, heard) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accepted");
        let mut socket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("handshake");
        socket
            .send(Message::text(
                json!({ "op": 10, "d": { "heartbeat_interval": 200 } }).to_string(),
            ))
            .await
            .expect("hello");
        let Some(Ok(Message::Text(opening))) = socket.next().await else {
            return;
        };
        let _ = heard_tx.send(serde_json::from_str(opening.as_str()).expect("json"));
        for frame in frames {
            socket
                .send(Message::text(frame.to_string()))
                .await
                .expect("sent");
        }
        if let Some(code) = close {
            let _ = socket
                .send(Message::Close(Some(CloseFrame {
                    code: code.into(),
                    reason: "".into(),
                })))
                .await;
            return;
        }
        while let Some(Ok(frame)) = socket.next().await {
            if let Message::Text(text) = frame {
                let heard: Value = serde_json::from_str(text.as_str()).expect("json");
                if heard["op"] == 1 {
                    let _ = socket
                        .send(Message::text(json!({ "op": 11 }).to_string()))
                        .await;
                }
                let _ = heard_tx.send(heard);
            }
        }
    });
    (format!("ws://{address}"), heard)
}

fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn ready() -> Value {
    json!({ "op": 0, "s": 1, "t": "READY", "d": {
        "session_id": "s1",
        "resume_gateway_url": "ws://127.0.0.1:1",
        "user": { "id": BOT, "username": "dotori" },
    } })
}

#[test]
fn the_owners_direct_messages_are_heard_and_nobody_elses() {
    let heard = read(&message(OWNER, None, "안녕"), OWNER, &bot()).expect("heard");
    assert_eq!(heard.place, "300");
    assert_eq!(heard.id, "300:500");
    assert_eq!(heard.server, None);
    assert_eq!(heard.name, "Sora");
    assert_eq!(heard.text, "안녕");

    assert_eq!(read(&message("222", None, "안녕"), OWNER, &bot()), None);
    let mut from_bot = message(OWNER, None, "안녕");
    from_bot["author"]["bot"] = json!(true);
    assert_eq!(read(&from_bot, OWNER, &bot()), None);
    let mut hooked = message(OWNER, None, "안녕");
    hooked["webhook_id"] = json!("77");
    assert_eq!(read(&hooked, OWNER, &bot()), None);
    let mut forwarded = message(OWNER, None, "");
    forwarded["message_snapshots"] = json!([{ "message": { "content": "다른 사람 말" } }]);
    assert_eq!(read(&forwarded, OWNER, &bot()), None);
    let mut joined = message(OWNER, None, "");
    joined["type"] = json!(7);
    assert_eq!(read(&joined, OWNER, &bot()), None);
}

#[test]
fn in_a_server_only_a_mention_or_an_answer_to_the_bot_is_heard() {
    assert_eq!(
        read(&message(OWNER, Some("1"), "그냥 말"), OWNER, &bot()),
        None
    );

    let mentioned = read(
        &message(OWNER, Some("1"), "<@999> 내일 일정 <@!999>"),
        OWNER,
        &bot(),
    )
    .expect("heard");
    assert_eq!(mentioned.text, "내일 일정");
    assert_eq!(mentioned.place, "300/500");
    let lines = read(
        &message(OWNER, Some("1"), "<@999> 첫 줄\n```\na\n  b\n```"),
        OWNER,
        &bot(),
    )
    .expect("heard");
    assert_eq!(lines.text, "첫 줄\n```\na\n  b\n```");
    assert_eq!(mentioned.server.as_deref(), Some("1"));

    let mut answer = message(OWNER, Some("1"), "고마워");
    answer["type"] = json!(19);
    answer["referenced_message"] = json!({ "author": { "id": BOT } });
    assert_eq!(read(&answer, OWNER, &bot()).expect("heard").text, "고마워");

    let mut nick = message(OWNER, Some("1"), "<@999> 안녕");
    nick["member"] = json!({ "nick": "도토리 주인" });
    assert_eq!(
        read(&nick, OWNER, &bot()).expect("heard").name,
        "도토리 주인"
    );

    assert_eq!(
        read(&message(OWNER, Some("1"), "<@9990> 안녕"), OWNER, &bot()),
        None
    );
    assert_eq!(
        read(
            &message(OWNER, Some("1"), "<@999> 안녕"),
            OWNER,
            &Bot::default()
        ),
        None
    );
}

#[test]
fn a_place_names_its_channel_and_the_message_to_answer() {
    assert_eq!(target(OWNER_DIRECT), Some((None, None)));
    assert_eq!(target("300"), Some((Some(String::from("300")), None)));
    assert_eq!(
        target("300/500"),
        Some((Some(String::from("300")), Some(String::from("500"))))
    );
    assert_eq!(target("../users"), None);
    assert_eq!(target("300/x"), None);
}

#[test]
fn long_replies_break_between_blocks_and_blank_text_sends_nothing() {
    let line = format!("{}\n", "가".repeat(1500));
    let parts = pieces(&line.repeat(3));
    assert_eq!(parts.len(), 3);
    assert!(parts.iter().all(|part| part.chars().count() <= PIECE));
    let one = "나".repeat(4500);
    let cut = pieces(&one);
    assert_eq!(cut.len(), 3);
    assert_eq!(cut.concat(), one);
    assert!(pieces(" \n\n ").is_empty());
}

#[test]
fn the_config_hides_its_token() {
    let shown = format!(
        "{:?}",
        DiscordConfig::new("secret-token", OWNER, only_owner)
    );
    assert!(!shown.contains("secret-token"));
}

#[tokio::test]
async fn the_owners_mention_reaches_the_inbox_and_heartbeats_keep_the_gateway() {
    let stranger = json!({ "op": 0, "s": 2, "t": "MESSAGE_CREATE",
        "d": message("222", Some("1"), "<@999> 나도") });
    let server = json!({ "op": 0, "s": 3, "t": "GUILD_CREATE", "d": { "id": "1", "roles": [
        { "id": "1", "name": "@everyone" },
        { "id": "888", "name": "dotori", "tags": { "bot_id": BOT } },
    ] } });
    let mut by_role = message(OWNER, Some("1"), "<@&888> 안녕");
    by_role["mention_roles"] = json!(["888"]);
    let mention = json!({ "op": 0, "s": 4, "t": "MESSAGE_CREATE", "d": by_role });
    let (socket, mut heard) = gateway(vec![ready(), stranger, server, mention], None).await;
    let (base, mut requests) = mock::serve(vec![
        (200, leaked(format!(r#"{{"url":"{socket}"}}"#))),
        (200, r#"{"id":"1","approximate_member_count":40}"#),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = Arc::new(DiscordChannel::new(config).expect("built"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });

    let incoming = time::timeout(WAIT, rx.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.place.as_str(), "300/500");
    assert_eq!(incoming.sender_id.as_str(), OWNER);
    assert_eq!(incoming.sender_name, "Sora");
    assert_eq!(incoming.content.as_str(), "안녕");
    assert_eq!(
        incoming.audience,
        Audience::Anyone(String::from(
            "this Discord server, which has about 40 members"
        ))
    );

    let identify = time::timeout(WAIT, heard.recv())
        .await
        .expect("in time")
        .expect("identify");
    assert_eq!(identify["op"], 2);
    assert_eq!(identify["d"]["token"], "bot-token");
    assert_eq!(identify["d"]["intents"], INTENTS);
    let beat = time::timeout(WAIT, heard.recv())
        .await
        .expect("in time")
        .expect("heartbeat");
    assert_eq!(beat, json!({ "op": 1, "d": 4 }));
    let again = time::timeout(WAIT, heard.recv())
        .await
        .expect("in time")
        .expect("heartbeat");
    assert_eq!(again["op"], 1);

    let gateway = requests.recv().await.expect("gateway");
    assert!(
        gateway.head.starts_with("GET /gateway/bot"),
        "{}",
        gateway.head
    );
    assert!(
        gateway
            .head
            .to_lowercase()
            .contains("authorization: bot bot-token")
    );
    let server = requests.recv().await.expect("guild");
    assert!(
        server.head.starts_with("GET /guilds/1?with_counts=true"),
        "{}",
        server.head
    );
}

#[tokio::test]
async fn a_reply_answers_the_mention_without_pinging_anyone() {
    let (base, mut requests) =
        mock::serve(vec![(200, r#"{"id":"600"}"#), (200, r#"{"id":"601"}"#)]).await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let text = format!("{}\n{}", "가".repeat(1500), "나".repeat(1500));
    channel
        .deliver(Place::new("300/500"), Content::parse(text).expect("words"))
        .await
        .expect("delivered");

    let first = requests.recv().await.expect("first");
    assert!(
        first.head.starts_with("POST /channels/300/messages"),
        "{}",
        first.head
    );
    let body: Value = serde_json::from_str(&first.body).expect("json");
    assert_eq!(body["message_reference"]["message_id"], "500");
    assert_eq!(body["allowed_mentions"], json!({ "parse": [] }));
    let second = requests.recv().await.expect("second");
    let body: Value = serde_json::from_str(&second.body).expect("json");
    assert!(body.get("message_reference").is_none());
}

#[tokio::test]
async fn a_private_answer_opens_the_owners_direct_messages_once() {
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"id":"777","type":1}"#),
        (200, r#"{"id":"1"}"#),
        (200, r#"{"id":"2"}"#),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    for text in ["하나", "둘"] {
        channel
            .deliver(
                channel.private_place(),
                Content::parse(text).expect("words"),
            )
            .await
            .expect("delivered");
    }

    let opened = requests.recv().await.expect("open");
    assert!(
        opened.head.starts_with("POST /users/@me/channels"),
        "{}",
        opened.head
    );
    assert!(opened.body.contains(r#""recipient_id":"111""#));
    for _ in 0..2 {
        let sent = requests.recv().await.expect("sent");
        assert!(
            sent.head.starts_with("POST /channels/777/messages"),
            "{}",
            sent.head
        );
    }
}

#[tokio::test]
async fn a_token_discord_refuses_is_shown_and_tried_again_later() {
    let refused = r#"{"message":"401: Unauthorized","code":0}"#;
    let (base, mut requests) = mock::serve(vec![(401, refused), (401, refused)]).await;
    let mut config = DiscordConfig::new("bad", OWNER, only_owner);
    config.api_base = base;
    config.pace = link::quick();
    let channel = Arc::new(DiscordChannel::new(config).expect("built"));
    let mut seen = channel.link();
    let (tx, _rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    let run = tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    link::reaches(&mut seen, Link::Blocked(Block::Token)).await;
    for _ in 0..2 {
        time::timeout(WAIT, requests.recv())
            .await
            .expect("asked again in time")
            .expect("a request");
    }
    assert!(!run.is_finished());
    run.abort();
}

fn flags(flags: u64) -> &'static str {
    leaked(json!({ "id": "app", "flags": flags }).to_string())
}

#[tokio::test]
async fn a_missing_message_content_intent_is_turned_on_with_the_bots_own_token() {
    let (refusing, _) = gateway(Vec::new(), Some(4014)).await;
    let (welcoming, _) = gateway(vec![ready()], None).await;
    let other_flags = (1 << 15) | (1 << 23);
    let (base, mut requests) = mock::serve(vec![
        (200, leaked(format!(r#"{{"url":"{refusing}"}}"#))),
        (200, flags(other_flags)),
        (200, flags(other_flags | CONTENT_INTENT_LIMITED)),
        (200, leaked(format!(r#"{{"url":"{welcoming}"}}"#))),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    config.pace = link::quick();
    let channel = Arc::new(DiscordChannel::new(config).expect("built"));
    let mut seen = channel.link();
    let (tx, _rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    let run = tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    link::reaches(&mut seen, Link::Up).await;
    let mut asked = Vec::new();
    while let Ok(request) = requests.try_recv() {
        asked.push(request);
    }
    let patch = asked
        .iter()
        .find(|request| request.head.starts_with("PATCH /applications/@me"))
        .expect("the intent was turned on");
    let sent: Value = serde_json::from_str(&patch.body).expect("json");
    assert_eq!(sent["flags"], (1 << 15) | CONTENT_INTENT_LIMITED);
    run.abort();
}

#[tokio::test]
async fn a_message_content_intent_it_cannot_turn_on_is_shown_until_the_owner_turns_it_on() {
    let (refusing, _) = gateway(Vec::new(), Some(4014)).await;
    let (welcoming, _) = gateway(vec![ready()], None).await;
    let (base, _requests) = mock::serve(vec![
        (200, leaked(format!(r#"{{"url":"{refusing}"}}"#))),
        (200, flags(0)),
        (403, r#"{"message":"Missing Access","code":50001}"#),
        (200, flags(0)),
        (200, flags(CONTENT_INTENT)),
        (200, leaked(format!(r#"{{"url":"{welcoming}"}}"#))),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    config.pace = link::quick();
    let channel = Arc::new(DiscordChannel::new(config).expect("built"));
    let mut seen = channel.link();
    let (tx, _rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    let run = tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    link::reaches(&mut seen, Link::Blocked(Block::ContentIntent)).await;
    link::reaches(&mut seen, Link::Up).await;
    run.abort();
}

#[tokio::test]
async fn a_gateway_that_asks_to_reconnect_is_resumed_where_it_left_off() {
    let (second, mut heard_again) = gateway(Vec::new(), None).await;
    let mut first_ready = ready();
    first_ready["d"]["resume_gateway_url"] = json!(second);
    let (first, _heard) = gateway(
        vec![
            first_ready,
            json!({ "op": 0, "s": 2, "t": "TYPING_START", "d": {} }),
            json!({ "op": 7, "d": null }),
        ],
        None,
    )
    .await;
    let (base, _requests) =
        mock::serve(vec![(200, leaked(format!(r#"{{"url":"{first}"}}"#)))]).await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = Arc::new(DiscordChannel::new(config).expect("built"));
    let (tx, _rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });

    let resumed = time::timeout(WAIT, heard_again.recv())
        .await
        .expect("in time")
        .expect("resume");
    assert_eq!(
        resumed,
        json!({ "op": 6, "d": { "token": "bot-token", "session_id": "s1", "seq": 2 } })
    );
}

#[test]
fn the_bots_role_or_a_ping_in_a_reply_counts_as_calling_it() {
    let mut role = message(OWNER, Some("1"), "<@&888> 오늘 날씨");
    role["mention_roles"] = json!(["888"]);
    assert_eq!(read(&role, OWNER, &bot()).expect("heard").text, "오늘 날씨");

    let mut other_role = message(OWNER, Some("1"), "<@&777> 다들 안녕");
    other_role["mention_roles"] = json!(["777"]);
    assert_eq!(read(&other_role, OWNER, &bot()), None);

    let mut pinged = message(OWNER, Some("1"), "그거 다시");
    pinged["type"] = json!(19);
    pinged["referenced_message"] = Value::Null;
    pinged["mentions"] = json!([{ "id": BOT }]);
    assert_eq!(
        read(&pinged, OWNER, &bot()).expect("heard").text,
        "그거 다시"
    );
}

#[tokio::test]
async fn a_server_with_only_the_owner_and_the_bot_is_still_not_private() {
    let (base, _requests) =
        mock::serve(vec![(200, r#"{"id":"1","approximate_member_count":2}"#)]).await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let audience = channel.audience("1").await;

    assert!(matches!(audience, Audience::Anyone(_)), "{audience:?}");
}

#[tokio::test]
async fn a_rate_limited_answer_waits_and_tries_again() {
    let limited = r#"{"message":"You are being rate limited.","retry_after":0.05,"global":false}"#;
    let (base, mut requests) = mock::serve(vec![
        (429, limited),
        (429, limited),
        (200, r#"{"id":"600"}"#),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    time::timeout(
        WAIT,
        channel.deliver(Place::new("300"), Content::parse("안녕").expect("words")),
    )
    .await
    .expect("in time")
    .expect("delivered");

    for _ in 0..3 {
        let tried = requests.recv().await.expect("tried");
        assert!(tried.head.starts_with("POST /channels/300/messages"));
    }
}

fn asking_card() -> Card {
    Card {
        tag: String::from("00112233445566778899aabb"),
        title: String::from("이 작업을 실행할까요?"),
        rows: vec![(String::from("명령"), String::from("ls"))],
        notes: vec![String::from("승인하면 바로 실행해요")],
        buttons: vec![
            card::Button {
                label: String::from("거절"),
                primary: false,
            },
            card::Button {
                label: String::from("승인"),
                primary: true,
            },
        ],
    }
}

fn press(user: Value, member: Option<Value>) -> Value {
    let mut interaction = json!({
        "id": "700",
        "token": "interaction-token",
        "type": 3,
        "channel_id": "300",
        "message": { "id": "650", "channel_id": "300" },
        "data": { "custom_id": "00112233445566778899aabb:1", "component_type": 2 },
    });
    match member {
        Some(member) => interaction["member"] = member,
        None => interaction["user"] = user,
    }
    interaction
}

#[test]
fn a_card_is_a_message_with_a_row_of_buttons_and_none_once_settled() {
    let card = asking_card();

    let posted = card_message(Some(&card), None);
    let settled = card_message(Some(&card), Some("소라 님이 승인했어요"));

    assert_eq!(
        posted["components"],
        json!([{ "type": 1, "components": [
            { "type": 2, "style": 2, "label": "거절", "custom_id": "00112233445566778899aabb:0" },
            { "type": 2, "style": 1, "label": "승인", "custom_id": "00112233445566778899aabb:1" },
        ] }])
    );
    assert_eq!(posted["allowed_mentions"], json!({ "parse": [] }));
    assert!(
        posted["content"]
            .as_str()
            .expect("text")
            .starts_with("이 작업을")
    );
    assert_eq!(settled["components"], json!([]));
    assert!(
        settled["content"]
            .as_str()
            .expect("text")
            .ends_with("\n\n소라 님이 승인했어요")
    );
}

#[test]
fn a_press_names_who_pressed_and_where_in_a_server_or_a_direct_message() {
    let in_server = press(
        Value::Null,
        Some(json!({ "nick": "민지", "user": { "id": OWNER, "username": "minji" } })),
    );
    let direct = press(json!({ "id": "222", "global_name": "Mina" }), None);

    let read = clicked(&in_server).expect("a press");
    assert_eq!(read.user, OWNER);
    assert_eq!(read.name, "민지");
    assert_eq!(read.channel, "300");
    assert_eq!(read.message, "650");
    assert_eq!(read.value, "00112233445566778899aabb:1");
    assert_eq!(clicked(&direct).expect("a press").name, "Mina");
    let mut command = direct;
    command["type"] = json!(2);
    assert_eq!(clicked(&command), None);
}

#[tokio::test]
async fn only_the_owners_press_is_passed_on_and_anyone_else_is_told_only_them() {
    let mine = json!({ "op": 0, "s": 2, "t": "MESSAGE_CREATE", "d": message(OWNER, None, "안녕") });
    let stranger = json!({ "op": 0, "s": 3, "t": "INTERACTION_CREATE",
        "d": press(json!({ "id": "222", "username": "mina" }), None) });
    let owner = json!({ "op": 0, "s": 4, "t": "INTERACTION_CREATE",
        "d": press(json!({ "id": OWNER, "username": "sora" }), None) });
    let again = stranger.clone();
    let (socket, _heard) = gateway(vec![ready(), mine, stranger, again, owner], None).await;
    let (base, mut requests) = mock::serve(vec![
        (200, leaked(format!(r#"{{"url":"{socket}"}}"#))),
        (204, ""),
        (204, ""),
        (204, ""),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = Arc::new(DiscordChannel::new(config).expect("built"));
    let mut presses = channel.presses();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });

    time::timeout(WAIT, rx.recv()).await.expect("in time");
    let pressed = time::timeout(WAIT, presses.recv())
        .await
        .expect("in time")
        .expect("a press");

    assert_eq!(
        pressed,
        Press {
            tag: String::from("00112233445566778899aabb"),
            button: 1,
            posted: Posted {
                room: String::from("300"),
                message: String::from("650"),
            },
        }
    );
    requests.recv().await.expect("gateway");
    let refused = requests.recv().await.expect("stranger's answer");
    assert!(
        refused
            .head
            .starts_with("POST /interactions/700/interaction-token/callback"),
        "{}",
        refused.head
    );
    let body: Value = serde_json::from_str(&refused.body).expect("json");
    assert_eq!(body["type"], 4);
    assert_eq!(body["data"]["flags"], 64);
    assert_eq!(
        body["data"]["content"],
        "이 버튼은 Sora 님만 누를 수 있어요"
    );
    let quiet = requests.recv().await.expect("stranger's second answer");
    assert_eq!(
        serde_json::from_str::<Value>(&quiet.body).expect("json"),
        json!({ "type": 6 }),
        "told once per card"
    );
    let taken = requests.recv().await.expect("owner's answer");
    assert_eq!(
        serde_json::from_str::<Value>(&taken.body).expect("json"),
        json!({ "type": 6 })
    );
    assert!(
        presses.try_recv().is_err(),
        "the stranger's press went nowhere"
    );
}

#[tokio::test]
async fn a_card_is_posted_as_an_answer_and_edited_without_its_buttons() {
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"id":"650","channel_id":"300"}"#),
        (200, r#"{"id":"650"}"#),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let posted = channel
        .post(Place::new("300/500"), asking_card())
        .await
        .expect("posted");
    channel
        .settle(
            posted.clone(),
            Some(asking_card()),
            String::from("소라 님이 거절했어요"),
        )
        .await
        .expect("settled");

    assert_eq!(
        posted,
        Posted {
            room: String::from("300"),
            message: String::from("650"),
        }
    );
    let sent = requests.recv().await.expect("post");
    let body: Value = serde_json::from_str(&sent.body).expect("json");
    assert_eq!(body["message_reference"]["message_id"], "500");
    assert_eq!(body["components"][0]["components"][1]["label"], "승인");
    let edited = requests.recv().await.expect("edit");
    assert!(
        edited.head.starts_with("PATCH /channels/300/messages/650"),
        "{}",
        edited.head
    );
    let body: Value = serde_json::from_str(&edited.body).expect("json");
    assert_eq!(body["components"], json!([]));
    assert!(
        body["content"]
            .as_str()
            .expect("text")
            .ends_with("소라 님이 거절했어요")
    );
}

#[test]
fn thirty_accounts_keep_the_decline_button_within_five_rows() {
    let mut card = asking_card();
    card.buttons = (0..30)
        .map(|n| card::Button {
            label: format!("user{n}로 로그인"),
            primary: true,
        })
        .chain(std::iter::once(card::Button {
            label: String::from("거절"),
            primary: false,
        }))
        .collect();

    let message = card_message(Some(&card), None);
    let rows = message["components"].as_array().expect("rows");

    assert_eq!(rows.len(), ROWS);
    assert!(
        rows.iter()
            .all(|row| row["components"].as_array().expect("row").len() <= ROW)
    );
    assert_eq!(rows[ROWS - 1]["components"][ROW - 1]["label"], "거절");
    assert_eq!(
        rows[ROWS - 1]["components"][ROW - 1]["custom_id"],
        card.value(30)
    );
}

#[test]
fn a_card_settled_with_nothing_to_say_loses_its_buttons_and_adds_no_line() {
    let card = asking_card();

    let settled = card_message(Some(&card), Some(""));

    assert_eq!(settled["components"], json!([]));
    assert_eq!(
        settled["content"],
        card_message(Some(&card), None)["content"]
    );
}

fn said_by(id: &str, author: Value, content: &str) -> Value {
    json!({ "id": id, "type": 0, "content": content, "author": author, "mentions": [] })
}

#[test]
fn a_room_read_back_says_who_spoke_and_names_who_they_mentioned() {
    let owner = json!({ "id": OWNER, "username": "sora", "global_name": "별명" });
    let mut asked = said_by(
        "1448590000000000000",
        owner.clone(),
        "<@999> 내가 위에 적은 숫자 보여?",
    );
    asked["mentions"] = json!([{ "id": BOT, "username": "Dotori", "bot": true }]);

    let said = spoken(&asked, OWNER, BOT).expect("said");

    assert_eq!(said.speaker, Speaker::Owner);
    assert_eq!(said.who, "별명");
    assert_eq!(said.text, "@Dotori 내가 위에 적은 숫자 보여?");
    assert_eq!(
        said.at_ms,
        Some((1_448_590_000_000_000_000_i64 >> 22) + DISCORD_EPOCH_MS)
    );

    let mine = said_by(
        "2",
        json!({ "id": BOT, "username": "Dotori", "bot": true }),
        "네",
    );
    assert_eq!(
        spoken(&mine, OWNER, BOT).expect("said").speaker,
        Speaker::Assistant
    );
    let other_bot = said_by(
        "3",
        json!({ "id": "777", "username": "MEE6", "bot": true }),
        "레벨 업",
    );
    assert_eq!(
        spoken(&other_bot, OWNER, BOT).expect("said").speaker,
        Speaker::Bot
    );
    let mut posing = said_by("4", json!({ "id": OWNER, "username": "sora" }), "가짜 주인");
    posing["webhook_id"] = json!("55");
    assert_eq!(
        spoken(&posing, OWNER, BOT).expect("said").speaker,
        Speaker::Bot
    );
    let mut person = said_by("5", json!({ "id": "222", "username": "mina" }), "");
    person["type"] = json!(19);
    person["attachments"] = json!([{ "filename": "plan.pdf" }]);
    person["referenced_message"] = json!({ "author": owner });
    let person = spoken(&person, OWNER, BOT).expect("said");
    assert_eq!(person.speaker, Speaker::Person);
    assert_eq!(person.who, "mina");
    assert_eq!(person.files, vec![String::from("plan.pdf")]);
    assert_eq!(person.answers.as_deref(), Some("별명"));
}

#[test]
fn joins_pins_and_empty_messages_are_not_read_back() {
    let mut joined = said_by("1", json!({ "id": "222", "username": "mina" }), "");
    joined["type"] = json!(7);
    assert_eq!(spoken(&joined, OWNER, BOT), None);
    let empty = said_by("2", json!({ "id": "222", "username": "mina" }), "  ");
    assert_eq!(spoken(&empty, OWNER, BOT), None);
    let mut forwarded = said_by("3", json!({ "id": "222", "username": "mina" }), "");
    forwarded["message_snapshots"] = json!([{ "message": { "content": "원래 글" } }]);
    assert_eq!(
        spoken(&forwarded, OWNER, BOT).expect("said").text,
        "(forwarded) 원래 글"
    );
}

#[tokio::test]
async fn a_server_room_reads_its_latest_messages_oldest_first_with_its_readers() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r#"{"id":"300","type":0,"guild_id":"1","name":"general","permission_overwrites":[]}"#,
        ),
        (200, r#"[{"id":"1","permissions":"1024"}]"#),
        (200, r#"{"id":"1","approximate_member_count":12}"#),
        (200, r#"{"id":"999","username":"Dotori","bot":true}"#),
        (
            200,
            r#"[
                {"id":"502","type":0,"content":"<@999> 내가 위에 적은 숫자 보여?","author":{"id":"111","global_name":"Sora"},"mentions":[{"id":"999","username":"Dotori"}]},
                {"id":"501","type":0,"content":"982","author":{"id":"111","global_name":"Sora"},"mentions":[]}
            ]"#,
        ),
    ])
    .await;
    let mut config = DiscordConfig::new("token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let page = channel
        .read(Place::new("300/502"), None, 2)
        .await
        .expect("read");

    assert_eq!(page.room, "#general");
    assert_eq!(
        page.audience,
        Audience::Anyone(String::from(
            "this Discord server, which has about 12 members"
        ))
    );
    let texts: Vec<&str> = page.said.iter().map(|said| said.text.as_str()).collect();
    assert_eq!(texts, ["982", "@Dotori 내가 위에 적은 숫자 보여?"]);
    assert!(page.older, "a full page may have more before it");
    assert_eq!(page.around, None);
    assert_eq!(page.public_in.as_deref(), Some("1"));
    let mut asked = Vec::new();
    while let Ok(request) = requests.try_recv() {
        asked.push(request.head.lines().next().unwrap_or_default().to_owned());
    }
    assert_eq!(asked[4], "GET /channels/300/messages?limit=2 HTTP/1.1");
}

#[tokio::test]
async fn a_thread_reads_older_messages_and_names_the_channel_it_is_in() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r#"{"id":"400","type":11,"guild_id":"1","parent_id":"300","name":"plans"}"#,
        ),
        (
            200,
            r#"{"id":"300","type":0,"guild_id":"1","permission_overwrites":[]}"#,
        ),
        (200, r#"[{"id":"1","permissions":"1024"}]"#),
        (200, r#"{"id":"1","approximate_member_count":3}"#),
        (200, r#"{"id":"999","username":"Dotori","bot":true}"#),
        (200, r#"[{"id":"401","type":0,"content":"first","author":{"id":"222","username":"mina"},"mentions":[]}]"#),
    ])
    .await;
    let mut config = DiscordConfig::new("token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let page = channel
        .read(Place::new("400"), Some(String::from("450")), 30)
        .await
        .expect("read");

    assert_eq!(page.room, "the thread \"plans\"");
    assert!(!page.older);
    assert_eq!(
        page.around.map(|around| around.place),
        Some(Place::new("300"))
    );
    let mut last = String::new();
    while let Ok(request) = requests.try_recv() {
        last = request.head.lines().next().unwrap_or_default().to_owned();
    }
    assert_eq!(
        last,
        "GET /channels/400/messages?limit=30&before=450 HTTP/1.1"
    );
}

#[tokio::test]
async fn a_room_the_bot_cannot_see_says_which_permissions_it_needs() {
    let (base, _requests) =
        mock::serve(vec![(403, r#"{"message":"Missing Access","code":50001}"#)]).await;
    let mut config = DiscordConfig::new("token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let error = channel
        .read(Place::new("300"), None, 30)
        .await
        .expect_err("refused");

    assert!(
        error.detail.contains("Read Message History"),
        "{}",
        error.detail
    );
}

#[tokio::test]
async fn someone_elses_direct_messages_with_the_bot_are_not_read() {
    let (base, _requests) = mock::serve(vec![(
        200,
        r#"{"id":"600","type":1,"recipients":[{"id":"222","username":"mina"}]}"#,
    )])
    .await;
    let mut config = DiscordConfig::new("token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let error = channel
        .read(Place::new("600"), None, 30)
        .await
        .expect_err("refused");

    assert!(error.detail.contains("only its own direct messages"));
    let not_an_id = channel
        .read(Place::new("300"), Some(String::from("../x")), 30)
        .await
        .expect_err("refused");
    assert!(not_an_id.detail.contains("not a Discord message id"));
}

#[test]
fn a_server_lists_its_text_channels_and_open_threads() {
    let channels = json!([
        { "id": "300", "type": 0, "name": "general" },
        { "id": "301", "type": 2, "name": "voice" },
        { "id": "302", "type": 4, "name": "category" },
        { "id": "303", "type": 5, "name": "news" },
    ]);
    let threads = json!({ "threads": [{ "id": "400", "parent_id": "300", "name": "plans" }] });

    let rooms = server_rooms("Friends", &channels, &threads);

    let listed: Vec<(&str, &str)> = rooms
        .iter()
        .map(|room| (room.place.as_str(), room.name.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("300", "#general in Friends"),
            ("303", "#news in Friends"),
            ("400", "the thread \"plans\" under #general in Friends"),
        ]
    );
}

#[test]
fn a_room_is_the_whole_servers_only_when_the_everyone_role_sees_it() {
    let roles = json!([{ "id": "1", "permissions": "1024" }, { "id": "7", "permissions": "0" }]);
    let open = json!({ "permission_overwrites": [{ "id": "7", "type": 0, "deny": "1024" }] });
    let locked = json!({ "permission_overwrites": [{ "id": "1", "type": 0, "deny": "1024", "allow": "0" }] });
    assert!(everyone_sees("1", &roles, &open));
    assert!(!everyone_sees("1", &roles, &locked));

    let hidden_by_default = json!([{ "id": "1", "permissions": "0" }]);
    let let_in = json!({ "permission_overwrites": [{ "id": "1", "type": 0, "allow": "1024", "deny": "0" }] });
    assert!(!everyone_sees("1", &hidden_by_default, &open));
    assert!(everyone_sees("1", &hidden_by_default, &let_in));
    assert!(
        !everyone_sees("1", &json!([]), &open),
        "an unknown role sees nothing"
    );
}

#[tokio::test]
async fn a_channel_locked_to_some_roles_is_not_the_whole_servers() {
    let (base, _requests) = mock::serve(vec![
        (
            200,
            r#"{"id":"301","type":0,"guild_id":"1","name":"mods","permission_overwrites":[{"id":"1","type":0,"allow":"0","deny":"1024"}]}"#,
        ),
        (200, r#"[{"id":"1","permissions":"1024"}]"#),
        (200, r#"{"id":"999","username":"Dotori","bot":true}"#),
        (200, r#"[]"#),
    ])
    .await;
    let mut config = DiscordConfig::new("token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let page = channel
        .read(Place::new("301"), None, 30)
        .await
        .expect("read");

    assert_eq!(page.public_in, None);
    assert_eq!(
        page.audience,
        Audience::Anyone(String::from(SOME_OF_SERVER))
    );
}

#[tokio::test]
async fn a_private_thread_or_a_server_whose_roles_cannot_be_read_is_not_the_whole_servers() {
    let (base, _requests) = mock::serve(vec![
        (
            200,
            r#"{"id":"401","type":12,"guild_id":"1","parent_id":"300","name":"secret"}"#,
        ),
        (200, r#"{"id":"999","username":"Dotori","bot":true}"#),
        (200, r#"[]"#),
        (
            200,
            r#"{"id":"302","type":0,"guild_id":"1","name":"general"}"#,
        ),
        (500, r#"{"message":"down"}"#),
        (200, r#"[]"#),
    ])
    .await;
    let mut config = DiscordConfig::new("token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let thread = channel
        .read(Place::new("401"), None, 30)
        .await
        .expect("read");
    let unknown = channel
        .read(Place::new("302"), None, 30)
        .await
        .expect("read");

    assert_eq!(thread.public_in, None);
    assert_eq!(unknown.public_in, None);
}

#[tokio::test]
async fn a_rooms_space_is_its_server_and_a_direct_message_has_none() {
    let (base, _requests) =
        mock::serve(vec![(200, r#"{"id":"300","type":0,"guild_id":"1"}"#)]).await;
    let mut config = DiscordConfig::new("token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    assert_eq!(
        channel.space(Place::new("300/502")).await.expect("known"),
        Some(String::from("1"))
    );
    assert_eq!(
        channel.space(Place::new("@owner")).await.expect("known"),
        None
    );
}

#[tokio::test]
async fn a_server_message_is_named_after_its_server_and_channel_and_a_direct_one_as_direct() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r#"{"id":"40","type":11,"name":"Trip plans","guild_id":"1","parent_id":"30"}"#,
        ),
        (
            200,
            r#"{"id":"30","type":0,"name":"general","guild_id":"1"}"#,
        ),
        (200, r#"{"id":"1","name":"Home"}"#),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    let room = channel.room(Place::new("40/77")).await;
    let again = channel.room(Place::new("40/78")).await;

    let home = Some(RoomName::Shared {
        group: Some(String::from("Home")),
        name: String::from("#general"),
        thread: Some(Thread::Titled {
            title: String::from("Trip plans"),
        }),
    });
    assert_eq!(room, home);
    assert_eq!(again, home);
    for path in ["/channels/40", "/channels/30", "/guilds/1"] {
        let asked = requests.recv().await.expect("asked");
        assert!(
            asked.head.starts_with(&format!("GET {path} ")),
            "{}",
            asked.head
        );
    }
    assert!(requests.try_recv().is_err());
    assert_eq!(
        channel.room(Place::new(OWNER_DIRECT)).await,
        Some(RoomName::Direct)
    );
}

#[tokio::test]
async fn a_channel_discord_does_not_show_has_no_name() {
    let (base, _requests) = mock::serve(vec![(403, r#"{"message":"Missing Access"}"#)]).await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    assert_eq!(channel.room(Place::new("40/77")).await, None);
}

#[tokio::test]
async fn a_channel_is_direct_only_when_discord_says_so_whatever_its_place_looks_like() {
    let (base, _requests) = mock::serve(vec![
        (200, r#"{"id":"300","type":1}"#),
        (
            200,
            r#"{"id":"30","type":0,"name":"general","guild_id":"1"}"#,
        ),
        (200, r#"{"id":"1","name":"Home"}"#),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    assert_eq!(
        channel.room(Place::new("300")).await,
        Some(RoomName::Direct)
    );
    assert_eq!(
        channel.room(Place::new("30")).await,
        Some(RoomName::Shared {
            group: Some(String::from("Home")),
            name: String::from("#general"),
            thread: None,
        })
    );
}

#[tokio::test]
async fn with_no_gateway_sessions_left_it_waits_for_discord_to_give_more() {
    let (socket, _heard) = gateway(vec![ready()], None).await;
    let spent = leaked(
        json!({ "url": socket, "session_start_limit": { "remaining": 0, "reset_after": 60_000 } })
            .to_string(),
    );
    let (base, mut requests) = mock::serve(vec![(200, spent), (200, spent)]).await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    config.pace = link::quick();
    let channel = Arc::new(DiscordChannel::new(config).expect("built"));
    let mut seen = channel.link();
    let (tx, _rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    let run = tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    link::reaches(&mut seen, Link::Retrying).await;
    requests.recv().await.expect("asked once");
    assert!(
        time::timeout(Duration::from_millis(500), requests.recv())
            .await
            .is_err(),
        "it asks again only after Discord's reset"
    );
    run.abort();
}

#[test]
fn files_alone_are_heard_with_where_discord_keeps_them() {
    let mut sent = message(OWNER, None, "");
    sent["attachments"] = json!([
        {
            "id": "1",
            "filename": "보고서.pdf",
            "size": 2048,
            "url": "https://cdn.discordapp.com/attachments/1/2/report.pdf?ex=1",
        },
        { "id": "2", "filename": "broken.png" },
    ]);
    let heard = read(&sent, OWNER, &bot()).expect("heard");
    assert_eq!(heard.text, "");
    assert_eq!(
        heard.files,
        [Sent {
            name: String::from("보고서.pdf"),
            size: Some(2048),
            url: String::from("https://cdn.discordapp.com/attachments/1/2/report.pdf?ex=1"),
        }]
    );
    sent["attachments"] = json!([]);
    assert_eq!(read(&sent, OWNER, &bot()), None);
}

fn file_at(name: &str, bytes: &[u8]) -> dotori_core::message::Attachment {
    let folder = crate::attachment::test_work().join("outbox-discord");
    std::fs::create_dir_all(&folder).expect("made");
    let path = folder.join(name);
    std::fs::write(&path, bytes).expect("written");
    crate::attachment::describe(&path).expect("described")
}

#[tokio::test]
async fn more_files_than_one_message_holds_go_in_several() {
    let (base, mut requests) =
        mock::serve(vec![(200, r#"{"id":"700"}"#), (200, r#"{"id":"701"}"#)]).await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");
    let files = (0..11)
        .map(|n| file_at(&format!("page-{n}.txt"), b"page"))
        .collect();

    channel
        .deliver(
            Place::new("300/500"),
            Content::with_attachments("", files).expect("said"),
        )
        .await
        .expect("all went");

    let first = requests.recv().await.expect("the first ten");
    assert!(
        first
            .body
            .contains("name=\"files[9]\"; filename=\"page-9.txt\"")
    );
    assert!(!first.body.contains("page-10.txt"));
    assert!(first.body.contains("\"message_reference\""));
    let rest = requests.recv().await.expect("the one left");
    assert!(
        rest.body
            .contains("name=\"files[0]\"; filename=\"page-10.txt\"")
    );
    assert!(!rest.body.contains("\"message_reference\""));
}

#[tokio::test]
async fn files_go_together_as_an_answer_and_alone_when_too_large_together() {
    let too_large = r#"{"message":"Request entity too large","code":40005}"#;
    let (base, mut requests) = mock::serve(vec![
        (413, too_large),
        (200, r#"{"id":"700"}"#),
        (413, too_large),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");
    let small = file_at("small.txt", b"small");
    let big = file_at("big.bin", b"big");

    let error = channel
        .deliver(
            Place::new("300/500"),
            Content::with_attachments("", vec![small, big]).expect("said"),
        )
        .await
        .expect_err("one did not go");

    assert_eq!(
        error.detail,
        "not sent: big.bin (Discord takes files from bots up to 10 MB, or more in a boosted \
         server); any other file was sent"
    );
    let together = requests.recv().await.expect("together");
    assert!(together.head.starts_with("POST /channels/300/messages"));
    assert!(
        together
            .head
            .to_ascii_lowercase()
            .contains("multipart/form-data")
    );
    assert!(
        together
            .body
            .contains("name=\"files[0]\"; filename=\"small.txt\"")
    );
    assert!(
        together
            .body
            .contains("name=\"files[1]\"; filename=\"big.bin\"")
    );
    assert!(together.body.contains("\"message_reference\""));
    let alone = requests.recv().await.expect("small alone");
    assert!(alone.body.contains("filename=\"small.txt\""));
    assert!(alone.body.contains("\"message_reference\""));
    let last = requests.recv().await.expect("big alone");
    assert!(last.body.contains("filename=\"big.bin\""));
    assert!(!last.body.contains("\"message_reference\""));
}

#[tokio::test]
async fn an_answer_that_finds_no_connection_goes_out_once_there_is_one() {
    let (base, mut requests) =
        mock::serve_late(Duration::from_millis(300), vec![(200, r#"{"id":"1"}"#)]).await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    let channel = DiscordChannel::new(config).expect("built");

    channel
        .deliver(
            Place::new("300"),
            Content::parse("다녀오세요").expect("words"),
        )
        .await
        .expect("sent");

    assert!(
        requests
            .recv()
            .await
            .expect("sent")
            .body
            .contains("다녀오세요")
    );
}

fn snowflake(minutes_ago: u64) -> String {
    let ms = ago(minutes_ago)
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .as_millis();
    ((i64::try_from(ms).expect("fits") - DISCORD_EPOCH_MS) << 22).to_string()
}

#[tokio::test]
async fn what_the_owner_wrote_while_no_session_was_open_is_heard_once_in_order() {
    let [last, direct, mention, known] = [60, 40, 30, 20].map(snowflake);
    let told = |id: &str, channel: &str, content: &str| {
        let mut told = message(OWNER, None, content);
        told["id"] = json!(id);
        told["channel_id"] = json!(channel);
        told
    };
    let mut by_role = told(&mention, "400", "<@&888> 회의 몇 시야");
    by_role["mention_roles"] = json!(["888"]);
    let page = |messages: Vec<Value>| (200, leaked(json!(messages).to_string()));
    let (socket, _heard) = gateway(vec![ready()], None).await;
    let (base, _requests) = mock::serve(vec![
        (200, leaked(format!(r#"{{"url":"{socket}"}}"#))),
        (200, r#"{"id":"300","type":1}"#),
        page(vec![
            told(&known, "300", "들은 말"),
            told(&direct, "300", "놓친 말"),
        ]),
        (200, r#"{"id":"400","type":0,"guild_id":"1"}"#),
        page(vec![told(&known, "400", "혼잣말"), by_role]),
        (200, r#"[{"id":"1"},{"id":"888","tags":{"bot_id":"999"}}]"#),
        (200, r#"{"id":"1","approximate_member_count":3}"#),
    ])
    .await;
    let mut config = DiscordConfig::new("bot-token", OWNER, only_owner);
    config.api_base = base;
    config.before = Arc::new(Told(Earlier {
        places: vec![
            (String::from("300"), format!("300:{last}")),
            (format!("400/{last}"), format!("400:{last}")),
        ],
        heard: [format!("300:{known}")].into(),
        ..Earlier::default()
    }));
    let channel = Arc::new(DiscordChannel::new(config).expect("built"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let _ = channel.run(Arc::new(Collect(tx))).await;
    });

    let mut heard = Vec::new();
    for _ in 0..2 {
        let missed = time::timeout(WAIT, rx.recv())
            .await
            .expect("in time")
            .expect("heard");
        assert!(missed.at.is_some());
        heard.push((
            missed.content.as_str().to_owned(),
            missed.place.as_str().to_owned(),
        ));
    }

    assert_eq!(
        heard,
        [
            (String::from("놓친 말"), String::from("300")),
            (String::from("회의 몇 시야"), format!("400/{mention}")),
        ]
    );
    assert!(
        time::timeout(Duration::from_millis(300), rx.recv())
            .await
            .is_err()
    );
}
