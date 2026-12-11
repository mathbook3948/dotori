use std::time::Duration;

use dotori_core::channel::InboxClosedError;
use futures_util::SinkExt;
use futures_util::StreamExt;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time;

use super::*;
use crate::channel::link::Block;
use crate::llm::mock;

const WAIT: Duration = Duration::from_secs(5);

struct Collect(mpsc::UnboundedSender<Incoming>);

impl Inbox for Collect {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let _ = self.0.send(incoming);
        Box::pin(async { Ok(()) })
    }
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
            r#"{"ok":true,"user":{"name":"yuno","real_name":"Yuno","profile":{"display_name":""}}}"#,
        ),
    ])
    .await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1");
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
    assert_eq!(incoming.sender_name, "Yuno");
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
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1");
    config.api_base = base;
    let channel = SlackChannel::new(config).expect("built");
    channel
        .deliver(Place::new("C1/10.5"), String::from("네"))
        .await
        .expect("delivered");
    let post = requests.recv().await.expect("chat.postMessage");
    assert!(post.head.starts_with("POST /chat.postMessage"));
    let body: serde_json::Value = serde_json::from_str(&post.body).expect("json");
    assert_eq!(
        body,
        serde_json::json!({ "channel": "C1", "thread_ts": "10.5", "text": "네" })
    );
}

#[tokio::test]
async fn a_refused_reply_is_a_delivery_error() {
    let (base, _requests) =
        mock::serve(vec![(200, r#"{"ok":false,"error":"channel_not_found"}"#)]).await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1");
    config.api_base = base;
    let channel = SlackChannel::new(config).expect("built");
    let error = channel
        .deliver(Place::new("D1"), String::from("hi"))
        .await
        .expect_err("refused");
    assert_eq!(error.detail, "chat.postMessage failed: channel_not_found");
}

#[tokio::test]
async fn a_revoked_token_is_shown_and_tried_again_later() {
    let revoked = r#"{"ok":false,"error":"invalid_auth"}"#;
    let (base, mut requests) = mock::serve(vec![(200, revoked), (200, revoked)]).await;
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1");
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
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1");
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
    let shown = format!("{:?}", SlackConfig::new("xapp-secret", "xoxb-secret", "U1"));
    assert!(!shown.contains("secret"), "{shown}");
}

fn channel_at(base: String) -> SlackChannel {
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1");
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
            .deliver(channel.private_place(), String::from(text))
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
        assert_eq!(body, serde_json::json!({ "channel": "D9", "text": text }));
    }
}

fn asking_card() -> Card {
    Card {
        tag: String::from("00112233445566778899aabb"),
        title: String::from("dotori가 이 일을 해도 될지 물어요"),
        rows: vec![(String::from("명령"), String::from("rm <@U9> *a*"))],
        cut: true,
        notes: vec![String::from("허락하면 바로 실행해요")],
        buttons: vec![
            card::Button {
                label: String::from("거절"),
                primary: false,
            },
            card::Button {
                label: String::from("허락"),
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
            String::from("김민지 님이 허락했어요"),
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
    assert!(body.to_string().contains(card::WHOLE_ON_PC));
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
        "김민지 님이 허락했어요"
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
    let mut config = SlackConfig::new("xapp-1", "xoxb-1", "U1");
    config.api_base = base;
    let channel = SlackChannel::new(config).expect("built");

    let general = Some(naming::RoomName::Shared {
        group: None,
        name: String::from("#general"),
        thread: None,
    });
    assert_eq!(channel.room(Place::new("C1")).await, general);
    assert_eq!(
        channel.room(Place::new("C1/11.5")).await,
        Some(naming::RoomName::Shared {
            group: None,
            name: String::from("#general"),
            thread: Some(Thread::Untitled),
        })
    );
    assert_eq!(
        channel.room(Place::new("G1/12.5")).await,
        Some(naming::RoomName::Shared {
            group: None,
            name: String::from("Mina, dotori"),
            thread: Some(Thread::Untitled),
        })
    );
    assert_eq!(
        channel.room(Place::new("D1")).await,
        Some(naming::RoomName::Direct)
    );
    assert_eq!(
        channel.room(Place::new(OWNER_DIRECT)).await,
        Some(naming::RoomName::Direct)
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
