use std::time::Duration;

use dotori_core::channel::InboxClosedError;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use futures_util::SinkExt;
use futures_util::StreamExt;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time;

use crate::channel::card::Card;
use crate::channel::card::Cards;
use crate::channel::earlier::Apart;
use crate::channel::earlier::Earlier;
use crate::channel::earlier::Told;
use crate::channel::earlier::ago;
use crate::channel::link::Block;
use crate::channel::room::Rooms;
use crate::channel::room::Speaker;
use crate::llm::mock;

use super::rooms::home;
use super::rooms::named;
use super::rooms::spoken;
use super::*;

fn only_owner(owner: &str) -> String {
    format!("이 버튼은 {owner} 님만 누를 수 있어요")
}

const WAIT: Duration = Duration::from_secs(5);

struct Collect(mpsc::UnboundedSender<Incoming>);

impl Inbox for Collect {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let _ = self.0.send(incoming);
        Box::pin(async { Ok(()) })
    }
}

const HELLO: &str = r#"{"type":"hello"}"#;

async fn slack_with(
    earlier: Earlier,
    read: Vec<(u16, &'static str)>,
) -> (
    mpsc::UnboundedReceiver<Incoming>,
    mpsc::UnboundedReceiver<mock::Captured>,
) {
    let (socket_url, _) = socket(vec![String::from(HELLO)]).await;
    let mut replies = vec![
        (200, r#"{"ok":true,"user_id":"UBOT"}"#),
        (
            200,
            leaked(format!(r#"{{"ok":true,"url":"{socket_url}"}}"#)),
        ),
    ];
    replies.extend(read);
    let (base, mut requests) = mock::serve(replies).await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1", only_owner);
    config.api_base = base;
    config.pace = link::quick();
    config.before = Arc::new(Told(earlier));
    let channel = Arc::new(SlackChannel::new(config).expect("built"));
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let _ = channel.run(Arc::new(Collect(tx))).await;
    });
    for _ in 0..2 {
        requests.recv().await.expect("asked");
    }
    (rx, requests)
}

async fn socket(frames: Vec<String>) -> (String, mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("has address");
    let (heard_tx, heard) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accepted");
        let mut socket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("handshake");
        for frame in frames {
            socket.send(Message::text(frame)).await.expect("sent");
        }
        while let Some(Ok(frame)) = socket.next().await {
            if let Message::Text(text) = frame {
                let _ = heard_tx.send(text.as_str().to_owned());
            }
        }
    });
    (format!("ws://{address}"), heard)
}

fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

#[tokio::test]
async fn the_owners_mention_reaches_the_inbox_with_their_name_and_is_acknowledged() {
    let stranger = r#"{"type":"events_api","envelope_id":"e0","payload":{"event":{"type":"app_mention","channel":"C1","user":"U2","text":"<@UBOT> 나도","ts":"10.4"}}}"#;
    let mention = r#"{"type":"events_api","envelope_id":"e1","payload":{"event":{"type":"app_mention","channel":"C1","user":"U1","text":"<@UBOT> 안녕","ts":"10.5"}}}"#;
    let (socket_url, mut heard) = socket(vec![
        String::from(r#"{"type":"hello"}"#),
        String::from(stranger),
        String::from(mention),
    ])
    .await;
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"ok":true,"user_id":"UBOT"}"#),
        (200, leaked(format!(r#"{{"ok":true,"url":"{socket_url}"}}"#))),
        (
            200,
            r#"{"ok":true,"channel":{"id":"C1","is_channel":true,"is_private":false,"num_members":40}}"#,
        ),
        (
            200,
            r#"{"ok":true,"user":{"name":"sora","real_name":"Sora","profile":{"display_name":""}}}"#,
        ),
    ])
    .await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1", only_owner);
    config.api_base = base;
    let channel = Arc::new(SlackChannel::new(config).expect("built"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });

    let incoming = time::timeout(WAIT, rx.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.id.as_str(), "C1/10.5");
    assert_eq!(incoming.place.as_str(), "C1/10.5");
    assert_eq!(incoming.sender_id.as_str(), "U1");
    assert_eq!(incoming.sender_name, "Sora");
    assert_eq!(incoming.content.as_str(), "안녕");
    assert_eq!(
        incoming.audience,
        Audience::Anyone(String::from("the Slack workspace"))
    );
    for envelope in ["e0", "e1"] {
        let ack = time::timeout(WAIT, heard.recv()).await.expect("in time");
        assert_eq!(
            ack.as_deref(),
            Some(format!(r#"{{"envelope_id":"{envelope}"}}"#).as_str())
        );
    }

    let auth = requests.recv().await.expect("auth.test");
    assert!(auth.head.starts_with("POST /auth.test"), "{}", auth.head);
    assert!(
        auth.head
            .to_lowercase()
            .contains("authorization: bearer xoxb-1")
    );
    let open = requests.recv().await.expect("apps.connections.open");
    assert!(open.head.starts_with("POST /apps.connections.open"));
    assert!(
        open.head
            .to_lowercase()
            .contains("authorization: bearer xapp-1")
    );
    let room = requests.recv().await.expect("conversations.info");
    assert!(
        room.head.starts_with("GET /conversations.info?channel=C1"),
        "{}",
        room.head
    );
    let info = requests.recv().await.expect("users.info");
    assert!(
        info.head.starts_with("GET /users.info?user=U1"),
        "{}",
        info.head
    );
}

#[tokio::test]
async fn a_reply_goes_to_the_thread_of_its_place() {
    let (base, mut requests) = mock::serve(vec![(200, r#"{"ok":true}"#)]).await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1", only_owner);
    config.api_base = base;
    let channel = SlackChannel::new(config).expect("built");
    channel
        .deliver(
            Place::new("C1/10.5"),
            Content::parse("**네** <!channel>").expect("words"),
        )
        .await
        .expect("delivered");
    let post = requests.recv().await.expect("chat.postMessage");
    assert!(post.head.starts_with("POST /chat.postMessage"));
    let body: serde_json::Value = serde_json::from_str(&post.body).expect("json");
    assert_eq!(
        body,
        serde_json::json!({
            "channel": "C1",
            "thread_ts": "10.5",
            "text": "**네** &lt;!channel&gt;",
            "blocks": [{ "type": "markdown", "text": "**네** \\<!channel\\>" }],
        })
    );
}

#[tokio::test]
async fn a_refused_reply_is_a_delivery_error() {
    let (base, _requests) =
        mock::serve(vec![(200, r#"{"ok":false,"error":"channel_not_found"}"#)]).await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1", only_owner);
    config.api_base = base;
    let channel = SlackChannel::new(config).expect("built");
    let error = channel
        .deliver(Place::new("D1"), Content::parse("hi").expect("words"))
        .await
        .expect_err("refused");
    assert_eq!(error.detail, "chat.postMessage failed: channel_not_found");
}

#[tokio::test]
async fn a_revoked_token_is_shown_and_tried_again_later() {
    let revoked = r#"{"ok":false,"error":"invalid_auth"}"#;
    let (base, mut requests) = mock::serve(vec![(200, revoked), (200, revoked)]).await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1", only_owner);
    config.api_base = base;
    config.pace = link::quick();
    let channel = Arc::new(SlackChannel::new(config).expect("built"));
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

#[tokio::test]
async fn a_missing_scope_is_shown_as_a_missing_permission() {
    let (base, _requests) =
        mock::serve(vec![(200, r#"{"ok":false,"error":"missing_scope"}"#)]).await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1", only_owner);
    config.api_base = base;
    config.pace = link::quick();
    let channel = Arc::new(SlackChannel::new(config).expect("built"));
    let mut seen = channel.link();
    let (tx, _rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    let run = tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    link::reaches(&mut seen, Link::Blocked(Block::Permission)).await;
    run.abort();
}

#[test]
fn the_config_hides_its_tokens() {
    let shown = format!(
        "{:?}",
        SlackConfig::new("xapp-secret", "xoxb-secret", "U1", only_owner)
    );
    assert!(!shown.contains("secret"), "{shown}");
}

fn channel_at(base: String) -> SlackChannel {
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1", only_owner);
    config.api_base = base;
    SlackChannel::new(config).expect("built")
}

#[tokio::test]
async fn a_private_room_names_a_few_members_and_counts_everyone_but_the_assistant() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r#"{"ok":true,"channel":{"id":"G1","is_group":true,"is_private":true,"num_members":4}}"#,
        ),
        (200, r#"{"ok":true,"members":["UBOT","U1","U2","U3"]}"#),
        (200, r#"{"ok":true,"user":{"name":"mina","real_name":"Mina"}}"#),
        (200, r#"{"ok":true,"user":{"name":"joon","real_name":"Joon"}}"#),
    ])
    .await;
    let channel = channel_at(base);

    let first = channel.audience("G1", "UBOT").await;
    let again = channel.audience("G1", "UBOT").await;

    assert_eq!(first, again);
    let Audience::People { mut some, total } = first else {
        panic!("expected people, got {first:?}");
    };
    some.sort();
    assert_eq!(some, vec![String::from("Joon"), String::from("Mina")]);
    assert_eq!(total, 3);
    let mut asked = Vec::new();
    while let Ok(request) = requests.try_recv() {
        asked.push(request.head.lines().next().unwrap_or_default().to_owned());
    }
    assert_eq!(asked.len(), 4, "{asked:?}");
}

#[tokio::test]
async fn a_private_room_with_only_the_owner_is_the_owners_alone() {
    let (base, _requests) = mock::serve(vec![
        (
            200,
            r#"{"ok":true,"channel":{"id":"G2","is_private":true,"num_members":2}}"#,
        ),
        (200, r#"{"ok":true,"members":["U1","UBOT"]}"#),
    ])
    .await;

    assert_eq!(
        channel_at(base).audience("G2", "UBOT").await,
        Audience::Owner
    );
}

#[tokio::test]
async fn a_room_that_cannot_be_looked_up_counts_as_seen_by_others() {
    let (base, _requests) =
        mock::serve(vec![(200, r#"{"ok":false,"error":"missing_scope"}"#)]).await;

    assert!(matches!(
        channel_at(base).audience("C9", "UBOT").await,
        Audience::Anyone(_)
    ));
}

#[tokio::test]
async fn a_private_reply_opens_the_owners_direct_messages_once() {
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"ok":true,"channel":{"id":"D9"}}"#),
        (200, r#"{"ok":true}"#),
        (200, r#"{"ok":true}"#),
    ])
    .await;
    let channel = channel_at(base);

    for text in ["one", "two"] {
        channel
            .deliver(
                channel.private_place(),
                Content::parse(text).expect("words"),
            )
            .await
            .expect("delivered");
    }

    let open = requests.recv().await.expect("conversations.open");
    assert!(open.head.starts_with("POST /conversations.open"));
    let body: serde_json::Value = serde_json::from_str(&open.body).expect("json");
    assert_eq!(body, serde_json::json!({ "users": "U1" }));
    for text in ["one", "two"] {
        let post = requests.recv().await.expect("chat.postMessage");
        let body: serde_json::Value = serde_json::from_str(&post.body).expect("json");
        assert_eq!(
            body,
            serde_json::json!({
                "channel": "D9",
                "text": text,
                "blocks": [{ "type": "markdown", "text": text }],
            })
        );
    }
}

fn asking_card() -> Card {
    Card {
        tag: String::from("00112233445566778899aabb"),
        title: String::from("이 작업을 실행할까요?"),
        rows: vec![(String::from("명령"), String::from("rm <@U9> *a*"))],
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

fn pressed_by(user: &str, envelope: &str) -> String {
    serde_json::json!({
        "type": "interactive",
        "envelope_id": envelope,
        "payload": {
            "type": "block_actions",
            "user": { "id": user },
            "channel": { "id": "C1" },
            "container": { "type": "message", "message_ts": "20.1", "channel_id": "C1" },
            "message": { "ts": "20.1", "thread_ts": "10.5" },
            "actions": [{ "action_id": "dotori-1", "value": "00112233445566778899aabb:1" }],
        },
    })
    .to_string()
}

#[tokio::test]
async fn only_the_owners_press_is_passed_on_and_anyone_else_is_told_only_them() {
    let (socket_url, mut heard) = socket(vec![
        String::from(r#"{"type":"hello"}"#),
        pressed_by("U2", "e0"),
        pressed_by("U2", "e2"),
        pressed_by("U1", "e1"),
    ])
    .await;
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"ok":true,"user_id":"UBOT"}"#),
        (200, leaked(format!(r#"{{"ok":true,"url":"{socket_url}"}}"#))),
        (
            200,
            r#"{"ok":true,"user":{"name":"minji","real_name":"김민지","profile":{"display_name":""}}}"#,
        ),
        (200, r#"{"ok":true}"#),
        (200, r#"{"ok":true}"#),
    ])
    .await;
    let channel = Arc::new(channel_at(base));
    let mut presses = channel.presses();
    let (tx, _rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });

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
                room: String::from("C1"),
                message: String::from("20.1"),
            },
        }
    );
    for envelope in ["e0", "e2", "e1"] {
        let ack = time::timeout(WAIT, heard.recv()).await.expect("in time");
        assert_eq!(
            ack.as_deref(),
            Some(format!(r#"{{"envelope_id":"{envelope}"}}"#).as_str())
        );
    }
    requests.recv().await.expect("auth.test");
    requests.recv().await.expect("apps.connections.open");
    let name = requests.recv().await.expect("users.info");
    assert!(
        name.head.starts_with("GET /users.info?user=U1"),
        "{}",
        name.head
    );
    let whisper = requests.recv().await.expect("chat.postEphemeral");
    assert!(
        whisper.head.starts_with("POST /chat.postEphemeral"),
        "{}",
        whisper.head
    );
    let body: serde_json::Value = serde_json::from_str(&whisper.body).expect("json");
    assert_eq!(
        body,
        serde_json::json!({
            "channel": "C1",
            "user": "U2",
            "thread_ts": "10.5",
            "text": "이 버튼은 김민지 님만 누를 수 있어요",
        })
    );
    assert!(
        presses.try_recv().is_err(),
        "the stranger's press went nowhere"
    );
    time::sleep(Duration::from_millis(100)).await;
    assert!(requests.try_recv().is_err(), "told once per card");
}

#[test]
fn thirty_accounts_keep_the_decline_button_among_the_actions() {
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

    let blocks = envelope::blocks(Some(&card), None);
    let actions = blocks.as_array().expect("blocks").last().expect("actions")["elements"]
        .as_array()
        .expect("buttons")
        .clone();

    assert_eq!(actions.len(), 25);
    assert_eq!(actions[24]["text"]["text"], "거절");
    assert_eq!(actions[24]["value"], card.value(30));
}

#[tokio::test]
async fn a_card_is_posted_with_buttons_in_its_thread_and_settled_without_them() {
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"ok":true,"channel":"C1","ts":"20.1"}"#),
        (200, r#"{"ok":true}"#),
    ])
    .await;
    let channel = channel_at(base);

    let posted = channel
        .post(Place::new("C1/10.5"), asking_card())
        .await
        .expect("posted");
    channel
        .settle(
            posted.clone(),
            Some(asking_card()),
            String::from("김민지 님이 승인했어요"),
        )
        .await
        .expect("settled");

    assert_eq!(
        posted,
        Posted {
            room: String::from("C1"),
            message: String::from("20.1"),
        }
    );
    let sent = requests.recv().await.expect("chat.postMessage");
    assert!(sent.head.starts_with("POST /chat.postMessage"));
    let body: serde_json::Value = serde_json::from_str(&sent.body).expect("json");
    assert_eq!(body["thread_ts"], "10.5");
    let blocks = body["blocks"].as_array().expect("blocks");
    let actions = blocks.last().expect("actions");
    assert_eq!(actions["type"], "actions");
    assert_eq!(
        actions["elements"][1]["value"],
        "00112233445566778899aabb:1"
    );
    assert_eq!(actions["elements"][1]["style"], "primary");
    assert_eq!(blocks[1]["fields"][1]["type"], "plain_text");
    assert_eq!(blocks[1]["fields"][1]["text"], "rm <@U9> *a*");
    assert!(body.to_string().contains("승인하면 바로 실행해요"));
    let updated = requests.recv().await.expect("chat.update");
    assert!(updated.head.starts_with("POST /chat.update"));
    let body: serde_json::Value = serde_json::from_str(&updated.body).expect("json");
    assert_eq!(
        (&body["channel"], &body["ts"]),
        (&serde_json::json!("C1"), &serde_json::json!("20.1"))
    );
    let blocks = body["blocks"].as_array().expect("blocks");
    assert!(blocks.iter().all(|block| block["type"] != "actions"));
    assert_eq!(
        blocks.last().expect("said")["text"]["text"],
        "김민지 님이 승인했어요"
    );
}

#[test]
fn a_title_cannot_mention_anyone() {
    let mut card = asking_card();
    card.title = String::from("<!channel> 별이가 이 일을 해도 될지 물어요");

    let blocks = envelope::blocks(Some(&card), None);

    assert_eq!(
        blocks[0]["text"]["text"],
        "*&lt;!channel&gt; 별이가 이 일을 해도 될지 물어요*"
    );
}

#[test]
fn a_card_settled_with_nothing_to_say_loses_its_buttons_and_adds_no_section() {
    let card = asking_card();

    let open = envelope::blocks(Some(&card), None);
    let settled = envelope::blocks(Some(&card), Some(""));

    let kept: Vec<&serde_json::Value> = open
        .as_array()
        .expect("blocks")
        .iter()
        .filter(|block| block["type"] != "actions")
        .collect();
    assert_eq!(
        settled
            .as_array()
            .expect("blocks")
            .iter()
            .collect::<Vec<_>>(),
        kept
    );
}

#[test]
fn a_message_read_back_names_who_said_it_and_who_it_mentions() {
    let message = json!({
        "type": "message",
        "user": "U2",
        "ts": "1765425480.000200",
        "text": "<@U1> <@UBOT> 회의는 3시 &amp; <#C1|general>",
        "files": [{ "name": "plan.pdf" }],
    });
    let users = named(&message);
    assert_eq!(users, ["U2", "U1", "UBOT"]);
    let names: HashMap<String, String> = [("U2", "Mina"), ("U1", "Sora"), ("UBOT", "dotori")]
        .into_iter()
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .collect();

    let said = spoken(&message, "U1", "UBOT", &names).expect("said");

    assert_eq!(said.who, "Mina");
    assert_eq!(said.speaker, Speaker::Person);
    assert_eq!(said.text, "@Sora @dotori 회의는 3시 & #general");
    assert_eq!(said.files, ["plan.pdf"]);
    assert_eq!(said.at_ms, Some(1_765_425_480_000));

    let mine = json!({ "user": "UBOT", "bot_id": "B1", "ts": "1.1", "text": "네" });
    assert_eq!(
        spoken(&mine, "U1", "UBOT", &names).expect("said").speaker,
        Speaker::Assistant
    );
    let app = json!({ "subtype": "bot_message", "bot_id": "B2", "username": "Jira", "ts": "1.2", "text": "티켓" });
    let app = spoken(&app, "U1", "UBOT", &names).expect("said");
    assert_eq!((app.speaker, app.who.as_str()), (Speaker::Bot, "Jira"));
    let joined = json!({ "subtype": "channel_join", "user": "U2", "ts": "1.3", "text": "joined" });
    assert_eq!(spoken(&joined, "U1", "UBOT", &names), None);
}

#[tokio::test]
async fn a_thread_reads_its_latest_messages_and_names_the_channel_it_is_in() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r#"{"ok":true,"channel":{"id":"C1","name":"general","is_channel":true,"is_private":false,"is_shared":false,"is_ext_shared":false,"is_org_shared":false,"is_pending_ext_shared":false,"context_team_id":"T1"}}"#,
        ),
        (200, r#"{"ok":true,"user_id":"UBOT"}"#),
        (
            200,
            r#"{"ok":true,"messages":[
                {"user":"U2","ts":"1.000100","text":"982"},
                {"user":"U1","ts":"1.000200","text":"<@UBOT> 위에 숫자 보여?"},
                {"user":"UBOT","bot_id":"B1","ts":"1.000300","text":"982요"}
            ]}"#,
        ),
        (
            200,
            r#"{"ok":true,"user":{"profile":{"display_name":"Sora"}}}"#,
        ),
        (
            200,
            r#"{"ok":true,"user":{"profile":{"display_name":"dotori"}}}"#,
        ),
        (
            200,
            r#"{"ok":true,"channel":{"id":"C1","is_channel":true,"is_private":false}}"#,
        ),
    ])
    .await;
    let channel = channel_at(base);

    let page = channel
        .read(Place::new("C1/1.000100"), None, 2)
        .await
        .expect("read");

    assert_eq!(page.room, "a thread in #general");
    let lines: Vec<(&str, &str)> = page
        .said
        .iter()
        .map(|said| (said.who.as_str(), said.text.as_str()))
        .collect();
    assert_eq!(
        lines,
        [("Sora", "@dotori 위에 숫자 보여?"), ("dotori", "982요")]
    );
    assert!(page.older, "the thread's first message was left out");
    assert_eq!(page.audience, Audience::Anyone(String::from(WORKSPACE)));
    assert_eq!(page.public_in.as_deref(), Some("T1"));
    assert_eq!(
        page.around.map(|around| (around.place, around.name)),
        Some((Place::new("C1"), String::from("#general")))
    );
    let mut asked = Vec::new();
    while let Ok(request) = requests.try_recv() {
        asked.push(request.head.lines().next().unwrap_or_default().to_owned());
    }
    assert_eq!(
        asked[2],
        "GET /conversations.replies?channel=C1&ts=1.000100&limit=1000 HTTP/1.1"
    );
}

#[tokio::test]
async fn a_thread_longer_than_one_page_is_read_to_its_end() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r#"{"ok":true,"channel":{"id":"C1","name":"general","is_channel":true,"is_private":false}}"#,
        ),
        (200, r#"{"ok":true,"user_id":"UBOT"}"#),
        (
            200,
            r#"{"ok":true,"has_more":true,"response_metadata":{"next_cursor":"bmV4dA"},"messages":[
                {"user":"U1","ts":"1.000100","text":"first"},
                {"user":"U1","ts":"1.000200","text":"second"}
            ]}"#,
        ),
        (
            200,
            r#"{"ok":true,"messages":[
                {"user":"U1","ts":"1.000100","text":"first"},
                {"user":"U1","ts":"1.000300","text":"third"},
                {"user":"U1","ts":"1.000400","text":"latest"}
            ]}"#,
        ),
        (
            200,
            r#"{"ok":true,"user":{"profile":{"display_name":"Mina"}}}"#,
        ),
        (
            200,
            r#"{"ok":true,"channel":{"id":"C1","is_channel":true,"is_private":false}}"#,
        ),
    ])
    .await;
    let channel = channel_at(base);

    let page = channel
        .read(Place::new("C1/1.000100"), None, 3)
        .await
        .expect("read");

    let lines: Vec<&str> = page.said.iter().map(|said| said.text.as_str()).collect();
    assert_eq!(lines, ["second", "third", "latest"]);
    assert!(page.older);
    let mut asked = Vec::new();
    while let Ok(request) = requests.try_recv() {
        asked.push(request.head.lines().next().unwrap_or_default().to_owned());
    }
    assert_eq!(
        asked[3],
        "GET /conversations.replies?channel=C1&ts=1.000100&limit=1000&cursor=bmV4dA HTTP/1.1"
    );
}

#[tokio::test]
async fn a_channel_reads_older_messages_before_a_timestamp() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r#"{"ok":true,"channel":{"id":"D1","is_im":true,"user":"U1"}}"#,
        ),
        (200, r#"{"ok":true,"user_id":"UBOT"}"#),
        (
            200,
            r#"{"ok":true,"has_more":true,"messages":[
                {"user":"UBOT","ts":"5.000002","text":"둘"},
                {"user":"U1","ts":"5.000001","text":"하나"}
            ]}"#,
        ),
        (
            200,
            r#"{"ok":true,"user":{"profile":{"display_name":"Sora"}}}"#,
        ),
        (
            200,
            r#"{"ok":true,"user":{"profile":{"display_name":"dotori"}}}"#,
        ),
    ])
    .await;
    let channel = channel_at(base);

    let page = channel
        .read(Place::new("D1"), Some(String::from("6.000000")), 2)
        .await
        .expect("read");

    let texts: Vec<&str> = page.said.iter().map(|said| said.text.as_str()).collect();
    assert_eq!(texts, ["하나", "둘"]);
    assert!(page.older);
    assert_eq!(page.audience, Audience::Owner);
    let mut asked = Vec::new();
    while let Ok(request) = requests.try_recv() {
        asked.push(request.head.lines().next().unwrap_or_default().to_owned());
    }
    assert_eq!(
        asked[2],
        "GET /conversations.history?channel=D1&limit=2&latest=6.000000&inclusive=false HTTP/1.1"
    );
}

#[tokio::test]
async fn a_missing_scope_says_which_scopes_to_add() {
    let (base, _requests) = mock::serve(vec![(
        200,
        r#"{"ok":false,"error":"missing_scope","needed":"channels:history"}"#,
    )])
    .await;

    let error = channel_at(base)
        .read(Place::new("C1"), None, 30)
        .await
        .expect_err("refused");

    assert!(
        error.detail.contains("channels:history"),
        "{}",
        error.detail
    );
    let bad = channel_at(String::from("http://127.0.0.1:1"))
        .read(Place::new("C1"), Some(String::from("1&x=2")), 30)
        .await
        .expect_err("refused");
    assert!(bad.detail.contains("not a Slack message timestamp"));
}

#[tokio::test]
async fn someone_elses_direct_messages_are_not_read_and_only_the_owners_are_listed() {
    let (base, _requests) = mock::serve(vec![
        (
            200,
            r#"{"ok":true,"channel":{"id":"D2","is_im":true,"user":"U2"}}"#,
        ),
        (
            200,
            r#"{"ok":true,"channels":[
                {"id":"C1","name":"general","is_channel":true},
                {"id":"D1","is_im":true,"user":"U1"},
                {"id":"D2","is_im":true,"user":"U2"},
                {"id":"G1","name":"mpdm-a--b-1","is_mpim":true}
            ],"response_metadata":{"next_cursor":""}}"#,
        ),
    ])
    .await;
    let channel = channel_at(base);

    let error = channel
        .read(Place::new("D2"), None, 30)
        .await
        .expect_err("refused");
    assert!(error.detail.contains("only its own direct messages"));

    let rooms = channel.rooms().await.expect("listed");
    let listed: Vec<(&str, &str)> = rooms
        .iter()
        .map(|room| (room.place.as_str(), room.name.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("C1", "#general"),
            ("@owner", "direct messages with the owner"),
            ("G1", "the group conversation mpdm-a--b-1"),
        ]
    );
}

#[test]
fn a_conversation_is_inside_its_workspace_only_when_slack_says_nobody_outside_is_in_it() {
    let inside = json!({
        "is_shared": false, "is_ext_shared": false, "is_org_shared": false,
        "is_pending_ext_shared": false, "context_team_id": "T1",
    });
    assert_eq!(home(&inside).as_deref(), Some("T1"));

    let mut connected = inside.clone();
    connected["is_ext_shared"] = json!(true);
    assert_eq!(home(&connected), None);
    let mut unsaid = inside.clone();
    unsaid
        .as_object_mut()
        .expect("object")
        .remove("is_org_shared");
    assert_eq!(home(&unsaid), None);
    let mut no_team = inside;
    no_team
        .as_object_mut()
        .expect("object")
        .remove("context_team_id");
    assert_eq!(home(&no_team), None);
}
#[tokio::test]
async fn a_slack_room_is_named_as_slack_shows_it() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r##"{"ok":true,"channel":{"id":"C1","name":"general","is_channel":true}}"##,
        ),
        (
            200,
            r#"{"ok":true,"channel":{"id":"G1","name":"mpdm-a--b-1","is_mpim":true}}"#,
        ),
        (200, r#"{"ok":true,"members":["U1","U2","UBOT"]}"#),
        (
            200,
            r#"{"ok":true,"user":{"profile":{"display_name":"Mina"}}}"#,
        ),
        (
            200,
            r#"{"ok":true,"user":{"profile":{"display_name":"dotori"}}}"#,
        ),
        (
            200,
            r#"{"ok":true,"channel":{"id":"D1","name":"U1","is_im":true}}"#,
        ),
    ])
    .await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1", only_owner);
    config.api_base = base;
    let channel = SlackChannel::new(config).expect("built");

    let general = Some(dotori_link::room::RoomName::Shared {
        group: None,
        name: String::from("#general"),
        thread: None,
    });
    assert_eq!(channel.room(Place::new("C1")).await, general);
    assert_eq!(
        channel.room(Place::new("C1/11.5")).await,
        Some(dotori_link::room::RoomName::Shared {
            group: None,
            name: String::from("#general"),
            thread: Some(Thread::Untitled),
        })
    );
    assert_eq!(
        channel.room(Place::new("G1/12.5")).await,
        Some(dotori_link::room::RoomName::Shared {
            group: None,
            name: String::from("Mina, dotori"),
            thread: Some(Thread::Untitled),
        })
    );
    assert_eq!(
        channel.room(Place::new("D1")).await,
        Some(dotori_link::room::RoomName::Direct)
    );
    assert_eq!(
        channel.room(Place::new(OWNER_DIRECT)).await,
        Some(dotori_link::room::RoomName::Direct)
    );
    let asked = requests.recv().await.expect("asked");
    assert!(
        asked.head.contains("conversations.info?channel=C1"),
        "{}",
        asked.head
    );
    let asked = requests.recv().await.expect("asked");
    assert!(
        asked.head.contains("conversations.info?channel=G1"),
        "{}",
        asked.head
    );
}

fn file_at(name: &str, bytes: &[u8]) -> dotori_core::message::Attachment {
    let folder = crate::attachment::test_work().join("outbox-slack");
    std::fs::create_dir_all(&folder).expect("made");
    let path = folder.join(name);
    std::fs::write(&path, bytes).expect("written");
    crate::attachment::describe(&path).expect("described")
}

#[tokio::test]
async fn files_are_uploaded_then_shared_together_in_the_thread() {
    let (store, mut stored) = mock::serve(vec![(200, "OK"), (200, "OK")]).await;
    let first = format!(r#"{{"ok":true,"upload_url":"{store}/up/1","file_id":"F1"}}"#);
    let second = format!(r#"{{"ok":true,"upload_url":"{store}/up/2","file_id":"F2"}}"#);
    let (base, mut requests) = mock::serve(vec![
        (200, Box::leak(first.into_boxed_str())),
        (200, Box::leak(second.into_boxed_str())),
        (200, r#"{"ok":true,"files":[]}"#),
    ])
    .await;
    let channel = channel_at(base);
    let notes = file_at("회의록.txt", b"notes");
    let chart = file_at("chart.png", b"\x89PNG\r\n\x1a\n chart");

    channel
        .deliver(
            Place::new("C1/10.5"),
            Content::with_attachments("", vec![notes, chart]).expect("said"),
        )
        .await
        .expect("delivered");

    let asked = requests.recv().await.expect("files.getUploadURLExternal");
    assert!(
        asked.head.starts_with(
            "POST /files.getUploadURLExternal?filename=%ED%9A%8C%EC%9D%98%EB%A1%9D.txt&length=5"
        ),
        "{}",
        asked.head
    );
    let up = stored.recv().await.expect("the upload");
    assert!(up.head.starts_with("POST /up/1"));
    assert!(
        up.head
            .to_ascii_lowercase()
            .contains("content-type: application/octet-stream")
    );
    assert_eq!(up.body, "notes", "the file's own bytes are the body");
    requests.recv().await.expect("files.getUploadURLExternal");
    stored.recv().await.expect("the upload");
    let shared = requests.recv().await.expect("files.completeUploadExternal");
    assert!(
        shared
            .head
            .starts_with("POST /files.completeUploadExternal")
    );
    let body: serde_json::Value = serde_json::from_str(&shared.body).expect("json");
    assert_eq!(
        body,
        serde_json::json!({
            "channel_id": "C1",
            "thread_ts": "10.5",
            "files": [
                { "id": "F1", "title": "회의록.txt" },
                { "id": "F2", "title": "chart.png" },
            ],
        })
    );
}

#[tokio::test]
async fn a_file_slack_will_not_take_says_which_scope_is_missing() {
    let (base, _requests) =
        mock::serve(vec![(200, r#"{"ok":false,"error":"missing_scope"}"#)]).await;
    let channel = channel_at(base);
    let notes = file_at("notes.txt", b"notes");

    let error = channel
        .deliver(
            Place::new("C1/10.5"),
            Content::with_attachments("", vec![notes]).expect("said"),
        )
        .await
        .expect_err("not sent");

    assert_eq!(
        error.detail,
        "not sent: notes.txt (files.getUploadURLExternal failed: missing_scope; the Slack app \
         needs the files:write bot scope); any other file was sent"
    );
}

fn ts(at: SystemTime) -> String {
    let since = at
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970");
    format!("{}.{:06}", since.as_secs(), since.subsec_micros())
}

fn page(messages: &[serde_json::Value]) -> (u16, &'static str) {
    (
        200,
        leaked(json!({ "ok": true, "messages": messages }).to_string()),
    )
}

async fn nothing_more(heard: &mut mpsc::UnboundedReceiver<Incoming>) {
    let more = time::timeout(Duration::from_millis(300), heard.recv()).await;
    assert!(more.is_err(), "{more:?}");
}

const SORA: (u16, &str) = (200, r#"{"ok":true,"user":{"name":"sora"}}"#);

#[tokio::test]
async fn what_the_owner_wrote_while_dotori_was_off_is_heard_once_in_order() {
    let [last, first, second] = [60, 40, 20].map(|minutes| ts(ago(minutes)));
    let (mut heard, mut requests) = slack_with(
        Earlier {
            places: vec![(String::from("D1"), format!("D1/{last}"))],
            heard: [format!("D1/{last}"), format!("D1/{second}")].into(),
            ..Earlier::default()
        },
        vec![
            page(&[
                json!({ "type": "message", "user": "U1", "text": "들었던 말", "ts": second }),
                json!({ "type": "message", "user": "U2", "text": "다른 사람", "ts": second }),
                json!({ "type": "message", "user": "UBOT", "text": "루틴 결과", "ts": second }),
                json!({ "type": "message", "user": "U1", "text": "놓친 말", "ts": first }),
            ]),
            SORA,
        ],
    )
    .await;

    let missed = time::timeout(WAIT, heard.recv())
        .await
        .expect("in time")
        .expect("heard");

    assert_eq!(missed.content.as_str(), "놓친 말");
    assert_eq!(missed.id.as_str(), format!("D1/{first}"));
    assert_eq!(missed.place.as_str(), "D1");
    assert_eq!(missed.audience, Audience::Owner);
    assert!(missed.at.is_some_and(|at| at < ago(39)));
    nothing_more(&mut heard).await;
    let read = requests.recv().await.expect("history");
    assert!(
        read.head
            .starts_with("GET /conversations.history?channel=D1&limit=100&oldest="),
        "{}",
        read.head
    );
}

#[tokio::test]
async fn in_a_channel_only_missed_mentions_are_heard_there_and_in_known_threads() {
    let [root, mention, reply] = [90, 40, 20].map(|minutes| ts(ago(minutes)));
    let (mut heard, mut requests) = slack_with(
        Earlier {
            places: vec![(format!("C1/{root}"), format!("C1/{root}"))],
            heard: [format!("C1/{root}")].into(),
            ..Earlier::default()
        },
        vec![
            page(&[
                json!({ "type": "message", "user": "U1", "text": "혼잣말", "ts": mention }),
                json!({ "type": "message", "user": "U1", "text": "<@UBOT> 새 질문", "ts": mention }),
            ]),
            page(&[
                json!({ "type": "message", "user": "U1", "text": "<@UBOT> 처음", "ts": root, "thread_ts": root }),
                json!({ "type": "message", "user": "U1", "text": "<@UBOT> 이어서", "ts": reply, "thread_ts": root }),
            ]),
            (200, r#"{"ok":true,"channel":{"id":"C1","is_channel":true}}"#),
            SORA,
        ],
    )
    .await;

    let mut places = Vec::new();
    for _ in 0..2 {
        let missed = time::timeout(WAIT, heard.recv())
            .await
            .expect("in time")
            .expect("heard");
        places.push((
            missed.content.as_str().to_owned(),
            missed.place.as_str().to_owned(),
        ));
    }

    assert_eq!(
        places,
        [
            (String::from("새 질문"), format!("C1/{mention}")),
            (String::from("이어서"), format!("C1/{root}")),
        ]
    );
    nothing_more(&mut heard).await;
    requests.recv().await.expect("history");
    let read = requests.recv().await.expect("replies");
    assert!(
        read.head
            .starts_with("GET /conversations.replies?channel=C1"),
        "{}",
        read.head
    );
}

#[tokio::test]
async fn a_workspace_never_heard_from_is_not_read_back() {
    let (mut heard, mut requests) = slack_with(Earlier::default(), vec![page(&[])]).await;

    nothing_more(&mut heard).await;
    assert!(requests.try_recv().is_err());
}

#[tokio::test]
async fn what_came_before_something_erased_is_not_heard_again() {
    let erased = ts(ago(30));
    let (mut heard, mut requests) = slack_with(
        Earlier {
            places: vec![(String::from("D1"), format!("D1/{}", ts(ago(60))))],
            erased: Some(ago(29)),
            ..Earlier::default()
        },
        vec![page(&[
            json!({ "type": "message", "user": "U1", "text": "지운 말", "ts": erased }),
        ])],
    )
    .await;

    nothing_more(&mut heard).await;
    requests.recv().await.expect("history");
}

#[tokio::test]
async fn what_another_pc_may_have_heard_waits_and_is_passed_over_once_answered() {
    let [last, answered, left, fresh] = [60, 40, 30, 1].map(|minutes| ts(ago(minutes)));
    let asked = json!({ "type": "message", "user": "U1", "text": "방금 한 말", "ts": fresh });
    let later = ts(SystemTime::now());
    let before = vec![
        json!({ "type": "message", "user": "U1", "text": "답 없는 말", "ts": left }),
        json!({ "type": "message", "user": "UBOT", "text": "답", "ts": ts(ago(39)) }),
        json!({ "type": "message", "user": "U1", "text": "답한 말", "ts": answered }),
    ];
    let waiting = [vec![asked.clone()], before.clone()].concat();
    let done = [
        vec![
            json!({ "type": "message", "user": "UBOT", "text": "늦은 답", "ts": later }),
            asked,
        ],
        before,
    ]
    .concat();
    let (mut heard, mut requests) = slack_with(
        Earlier {
            places: vec![(String::from("D1"), format!("D1/{last}"))],
            apart: Some(Apart {
                from: Some(ago(50)),
                to: None,
            }),
            ..Earlier::default()
        },
        vec![page(&waiting), SORA, page(&done)],
    )
    .await;

    let missed = time::timeout(WAIT, heard.recv())
        .await
        .expect("in time")
        .expect("heard");

    assert_eq!(missed.content.as_str(), "답 없는 말");
    nothing_more(&mut heard).await;
    for _ in 0..3 {
        requests.recv().await.expect("read again");
    }
}

#[tokio::test]
async fn a_read_that_fails_is_tried_again_and_a_missing_scope_is_not() {
    let missed = json!({ "type": "message", "user": "U1", "text": "놓친 말", "ts": ts(ago(20)) });
    let earlier = || Earlier {
        places: vec![(String::from("D1"), format!("D1/{}", ts(ago(60))))],
        ..Earlier::default()
    };
    let (mut heard, _requests) = slack_with(
        earlier(),
        vec![
            (200, r#"{"ok":false,"error":"internal_error"}"#),
            page(&[missed]),
            SORA,
        ],
    )
    .await;
    let found = time::timeout(WAIT, heard.recv())
        .await
        .expect("in time")
        .expect("heard");
    assert_eq!(found.content.as_str(), "놓친 말");

    let scope = (200, r#"{"ok":false,"error":"missing_scope"}"#);
    let (mut heard, mut requests) = slack_with(earlier(), vec![scope, scope]).await;
    nothing_more(&mut heard).await;
    requests.recv().await.expect("history");
    assert!(requests.try_recv().is_err());
}
