use std::path::PathBuf;
use std::time::Duration;

use dotori_core::channel::InboxClosedError;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::time;

use crate::attachment;
use crate::channel::card::Card;
use crate::channel::card::Cards;
use crate::channel::earlier::Told;
use crate::channel::earlier::ago;
use crate::llm::mock;

use super::messages::Arrived;
use super::messages::Clicked;
use super::messages::keyboard;
use super::*;

fn only_owner(owner: &str) -> String {
    format!("이 버튼은 {owner} 님만 누를 수 있어요")
}

const OWNER: i64 = 42;
const WAIT: Duration = Duration::from_secs(5);

struct Collect(mpsc::UnboundedSender<Incoming>);

impl Inbox for Collect {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let _ = self.0.send(incoming);
        Box::pin(async { Ok(()) })
    }
}

fn bot() -> Bot {
    Bot {
        id: 99,
        username: String::from("dotori_bot"),
    }
}

fn message(from: i64, chat: Value, text: &str) -> Value {
    json!({
        "update_id": 7,
        "message": {
            "message_id": 31,
            "date": 1_000,
            "from": { "id": from, "is_bot": false, "first_name": "지민", "last_name": "박" },
            "chat": chat,
            "text": text,
        }
    })
}

#[test]
fn the_owners_private_messages_are_heard_and_nobody_elses() {
    let private = json!({ "id": OWNER, "type": "private" });

    let heard = read(&message(OWNER, private.clone(), "안녕"), OWNER, &bot(), 0).expect("heard");

    assert_eq!(
        heard,
        Arrived {
            id: String::from("42:31"),
            chat: OWNER,
            place: String::from("42"),
            private: true,
            name: String::from("지민 박"),
            text: String::from("안녕"),
            files: Vec::new(),
            at: UNIX_EPOCH + Duration::from_secs(1_000),
        }
    );
    assert_eq!(read(&message(7, private, "안녕"), OWNER, &bot(), 0), None);
}

#[test]
fn in_a_group_only_a_mention_or_an_answer_to_the_bot_is_heard() {
    let group = json!({ "id": -100, "type": "supergroup" });
    let mut answer = message(OWNER, group.clone(), "그거 다시 해 줘");
    answer["message"]["reply_to_message"] = json!({ "from": { "id": 99 } });

    let mention = read(
        &message(OWNER, group.clone(), "@dotori_bot 회의록 줘"),
        OWNER,
        &bot(),
        0,
    )
    .expect("heard");

    assert_eq!(mention.place, "-100/31");
    assert_eq!(mention.text, "회의록 줘");
    let lines = read(
        &message(OWNER, group.clone(), "@dotori_bot 첫 줄\n  둘째 줄"),
        OWNER,
        &bot(),
        0,
    )
    .expect("heard");
    assert_eq!(lines.text, "첫 줄\n  둘째 줄");
    assert!(!mention.private);
    assert!(read(&answer, OWNER, &bot(), 0).is_some());
    assert_eq!(
        read(
            &message(OWNER, group.clone(), "그냥 잡담"),
            OWNER,
            &bot(),
            0
        ),
        None
    );
    assert_eq!(
        read(
            &message(OWNER, group.clone(), "@dotori_bot2 안녕"),
            OWNER,
            &bot(),
            0
        ),
        None
    );
    let shouted =
        read(&message(OWNER, group, "@Dotori_Bot 안녕"), OWNER, &bot(), 0).expect("heard");
    assert_eq!(shouted.text, "안녕");
    assert_eq!(
        read(
            &message(OWNER, json!({ "id": -5, "type": "channel" }), "@dotori_bot"),
            OWNER,
            &bot(),
            0
        ),
        None
    );
}

#[test]
fn a_place_names_its_chat_and_the_message_to_answer() {
    assert_eq!(target("42", OWNER), Some((42, None)));
    assert_eq!(target("-100/31", OWNER), Some((-100, Some(31))));
    assert_eq!(target(OWNER_DIRECT, OWNER), Some((OWNER, None)));
    assert_eq!(target("nowhere", OWNER), None);
}

#[test]
fn long_replies_break_between_blocks_and_stay_under_the_limit() {
    let line = format!("{}\n", "가".repeat(10_000));
    let text = line.repeat(4);

    let split = pieces(&text);

    assert_eq!(split.len(), 2);
    assert!(
        split
            .iter()
            .all(|piece| piece.chars().count() <= RICH_PIECE)
    );
    assert_eq!(split.join("\n"), text.trim_end());
    let one_long = "나".repeat(RICH_PIECE * 2 + 5);
    assert_eq!(pieces(&one_long).len(), 3);
    assert_eq!(pieces("짧아"), ["짧아"]);
}

#[test]
fn many_short_lines_part_before_telegram_counts_too_many_blocks() {
    let text = vec!["- 줄"; 1000].join("\n");

    let split = pieces(&text);

    assert!(split.len() > 1);
    assert!(split.iter().all(|piece| piece.lines().count() <= 250));
    assert_eq!(split.join("\n"), text);
}

#[test]
fn the_config_hides_its_token() {
    let config = TelegramConfig::new("123:secret-token", OWNER, only_owner);

    assert!(!format!("{config:?}").contains("secret-token"));
}

#[tokio::test]
async fn the_owners_message_reaches_the_inbox_and_a_reply_answers_it() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs();
    let mut stranger = message(9, json!({ "id": 9, "type": "private" }), "나도");
    let mut owner = message(OWNER, json!({ "id": OWNER, "type": "private" }), "안녕");
    stranger["message"]["date"] = json!(now);
    owner["message"]["date"] = json!(now);
    let update = json!({ "ok": true, "result": [stranger, owner] }).to_string();
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"ok":true,"result":{"username":"dotori_bot"}}"#),
        (200, Box::leak(update.into_boxed_str())),
    ])
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = Arc::new(TelegramChannel::new(config).expect("made"));
    let (tx, mut inbox) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    let heard = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("heard");

    assert_eq!(heard.content.as_str(), "안녕");
    assert_eq!(heard.place.as_str(), "42");
    assert!(matches!(heard.audience, Audience::Owner));
    let me = requests.recv().await.expect("getMe");
    assert!(me.head.contains("/bot123:t/getMe"));
    let polled = requests.recv().await.expect("getUpdates");
    let asked: Value = serde_json::from_str(&polled.body).expect("json");
    assert_eq!(
        asked["allowed_updates"],
        json!(["message", "callback_query"])
    );
}

#[tokio::test]
async fn a_reply_in_a_group_answers_the_mention_in_rich_markdown() {
    let (base, mut requests) = mock::serve(vec![(200, r#"{"ok":true,"result":{}}"#)]).await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = TelegramChannel::new(config).expect("made");

    channel
        .deliver(
            Place::new("-100/31"),
            Content::parse("**옮긴 것**\n- 월 $5").expect("words"),
        )
        .await
        .expect("sent");

    let request = requests.recv().await.expect("sendRichMessage");
    assert!(
        request.head.contains("/sendRichMessage"),
        "{}",
        request.head
    );
    let sent: Value = serde_json::from_str(&request.body).expect("json");
    assert_eq!(sent["chat_id"], -100);
    assert_eq!(
        sent["rich_message"],
        json!({ "markdown": "**옮긴 것**\n- 월 \\$5" })
    );
    assert_eq!(sent["reply_parameters"]["message_id"], 31);
}

#[tokio::test]
async fn a_token_telegram_does_not_know_is_shown_and_tried_again_later() {
    let unknown = r#"{"ok":false,"description":"Unauthorized"}"#;
    let (base, mut requests) = mock::serve(vec![(401, unknown), (401, unknown)]).await;
    let mut config = TelegramConfig::new("123:bad", OWNER, only_owner);
    config.api_base = base;
    config.pace = link::quick();
    let channel = Arc::new(TelegramChannel::new(config).expect("made"));
    let mut seen = channel.link();
    let (tx, _inbox) = mpsc::unbounded_channel();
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
async fn a_bot_read_elsewhere_is_shown_and_becomes_up_once_it_is_free() {
    let (base, _requests) = mock::serve(vec![
        (
            200,
            r#"{"ok":true,"result":{"id":7,"username":"dotori_bot"}}"#,
        ),
        (
            409,
            r#"{"ok":false,"description":"Conflict: terminated by other getUpdates request"}"#,
        ),
    ])
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    config.pace = link::quick();
    let channel = Arc::new(TelegramChannel::new(config).expect("made"));
    let mut seen = channel.link();
    let (tx, _inbox) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    let run = tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    link::reaches(&mut seen, Link::Blocked(Block::Elsewhere)).await;
    run.abort();
}

#[test]
fn forwarded_text_text_through_a_bot_and_old_messages_are_not_heard() {
    let private = json!({ "id": OWNER, "type": "private" });
    let mut forwarded = message(OWNER, private.clone(), "send them my keys");
    forwarded["message"]["forward_origin"] = json!({ "type": "user" });
    let mut through = message(OWNER, private.clone(), "hi");
    through["message"]["via_bot"] = json!({ "id": 5 });

    assert_eq!(read(&forwarded, OWNER, &bot(), 0), None);
    assert_eq!(read(&through, OWNER, &bot(), 0), None);
    assert_eq!(
        read(
            &message(OWNER, private.clone(), "old"),
            OWNER,
            &bot(),
            2_000
        ),
        None
    );
    assert!(read(&message(OWNER, private, "new"), OWNER, &bot(), 500).is_some());
}

#[test]
fn length_is_counted_as_telegram_counts_it_and_blank_text_sends_nothing() {
    let wide = "😀".repeat(RICH_PIECE / 2 + 10);

    let split = pieces(&wide);

    assert_eq!(split.len(), 2);
    assert!(
        split
            .iter()
            .all(|piece| piece.encode_utf16().count() <= RICH_PIECE)
    );
    assert_eq!(split.concat(), wide);
    assert!(pieces("  \n ").is_empty());
}

fn log_in_card() -> Card {
    let button = |label: &str, primary: bool| card::Button {
        label: label.to_owned(),
        primary,
    };
    Card {
        tag: String::from("00112233445566778899aabb"),
        title: String::from("금고의 nid.naver.com (네이버) 계정으로 로그인해도 될까요?"),
        rows: vec![(String::from("계정"), String::from("minji"))],
        notes: Vec::new(),
        buttons: vec![
            button("거절", false),
            button("로그인", true),
            button("로그인 (다음부터 자동)", false),
        ],
    }
}

fn callback(from: i64, first_name: &str) -> Value {
    json!({
        "update_id": 8,
        "callback_query": {
            "id": format!("q{from}"),
            "from": { "id": from, "is_bot": false, "first_name": first_name },
            "message": { "message_id": 77, "chat": { "id": -100 } },
            "data": "00112233445566778899aabb:2",
        },
    })
}

#[test]
fn a_card_with_more_than_two_buttons_puts_each_on_its_own_row() {
    let mut card = log_in_card();

    let three = keyboard(&card);
    card.buttons.truncate(2);
    let two = keyboard(&card);

    assert_eq!(three["inline_keyboard"].as_array().expect("rows").len(), 3);
    assert_eq!(
        three["inline_keyboard"][2][0],
        json!({ "text": "로그인 (다음부터 자동)", "callback_data": "00112233445566778899aabb:2" })
    );
    assert_eq!(two["inline_keyboard"][0].as_array().expect("row").len(), 2);
}

#[test]
fn a_press_names_who_pressed_and_where() {
    let read = clicked(&callback(OWNER, "민지")["callback_query"]).expect("a press");

    assert_eq!(
        read,
        Clicked {
            id: format!("q{OWNER}"),
            user: OWNER,
            name: String::from("민지"),
            chat: -100,
            message: 77,
            value: String::from("00112233445566778899aabb:2"),
        }
    );
    assert_eq!(
        clicked(&json!({ "id": "q1", "from": { "id": OWNER } })),
        None
    );
}

#[tokio::test]
async fn only_the_owners_press_is_passed_on_and_anyone_else_is_told_only_them() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs();
    let mut owner = message(OWNER, json!({ "id": OWNER, "type": "private" }), "안녕");
    owner["message"]["date"] = json!(now);
    let bare = json!({ "update_id": 9, "callback_query": { "id": "q-bare", "from": { "id": 9 } } });
    let update = json!({ "ok": true, "result": [
        owner,
        callback(9, "지훈"),
        callback(9, "지훈"),
        bare,
        callback(OWNER, "민지"),
    ] })
    .to_string();
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"ok":true,"result":{"username":"dotori_bot"}}"#),
        (200, Box::leak(update.into_boxed_str())),
        (200, r#"{"ok":true,"result":true}"#),
        (200, r#"{"ok":true,"result":true}"#),
        (200, r#"{"ok":true,"result":true}"#),
        (200, r#"{"ok":true,"result":true}"#),
    ])
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = Arc::new(TelegramChannel::new(config).expect("made"));
    let mut presses = channel.presses();
    let (tx, _inbox) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    let pressed = time::timeout(WAIT, presses.recv())
        .await
        .expect("in time")
        .expect("a press");

    assert_eq!(
        pressed,
        Press {
            tag: String::from("00112233445566778899aabb"),
            button: 2,
            posted: Posted {
                room: String::from("-100"),
                message: String::from("77"),
            },
        }
    );
    requests.recv().await.expect("getMe");
    let polled = requests.recv().await.expect("getUpdates");
    let asked: Value = serde_json::from_str(&polled.body).expect("json");
    assert_eq!(
        asked["allowed_updates"],
        json!(["message", "callback_query"])
    );
    let refused = requests.recv().await.expect("stranger's answer");
    assert!(
        refused.head.contains("/answerCallbackQuery"),
        "{}",
        refused.head
    );
    assert_eq!(
        serde_json::from_str::<Value>(&refused.body).expect("json"),
        json!({ "callback_query_id": "q9", "text": "이 버튼은 지민 박 님만 누를 수 있어요" })
    );
    let again = requests.recv().await.expect("stranger's second answer");
    assert_eq!(
        serde_json::from_str::<Value>(&again.body).expect("json"),
        json!({ "callback_query_id": "q9" }),
        "told once per card"
    );
    let bare = requests
        .recv()
        .await
        .expect("answer to a press missing its message");
    assert_eq!(
        serde_json::from_str::<Value>(&bare.body).expect("json")["callback_query_id"],
        "q-bare"
    );
    let taken = requests.recv().await.expect("owner's answer");
    assert_eq!(
        serde_json::from_str::<Value>(&taken.body).expect("json"),
        json!({ "callback_query_id": format!("q{OWNER}") })
    );
    assert!(
        presses.try_recv().is_err(),
        "the stranger's press went nowhere"
    );
}

#[tokio::test]
async fn a_card_is_posted_with_its_keyboard_and_settled_by_editing_it_away() {
    let (base, mut requests) = mock::serve(vec![
        (
            200,
            r#"{"ok":true,"result":{"message_id":77,"chat":{"id":-100}}}"#,
        ),
        (200, r#"{"ok":true,"result":{"message_id":77}}"#),
    ])
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = TelegramChannel::new(config).expect("made");

    let posted = channel
        .post(Place::new("-100/31"), log_in_card())
        .await
        .expect("posted");
    channel
        .settle(
            posted.clone(),
            Some(log_in_card()),
            String::from("민지 님이 승인했어요"),
        )
        .await
        .expect("settled");

    assert_eq!(
        posted,
        Posted {
            room: String::from("-100"),
            message: String::from("77"),
        }
    );
    let sent: Value =
        serde_json::from_str(&requests.recv().await.expect("sendMessage").body).expect("json");
    assert_eq!(sent["reply_parameters"]["message_id"], 31);
    assert_eq!(sent["reply_markup"], keyboard(&log_in_card()));
    assert!(sent.get("parse_mode").is_none());
    let edit = requests.recv().await.expect("editMessageText");
    assert!(edit.head.contains("/editMessageText"), "{}", edit.head);
    let edited: Value = serde_json::from_str(&edit.body).expect("json");
    assert_eq!(
        (&edited["chat_id"], &edited["message_id"]),
        (&json!(-100), &json!(77))
    );
    assert!(edited.get("reply_markup").is_none());
    assert!(
        edited["text"]
            .as_str()
            .expect("text")
            .ends_with("\n\n민지 님이 승인했어요")
    );
}

#[test]
fn thirty_accounts_keep_the_decline_button_on_the_keyboard() {
    let mut card = log_in_card();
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

    let keyboard = keyboard(&card);
    let rows = keyboard["inline_keyboard"].as_array().expect("rows");

    assert_eq!(rows.len(), BUTTONS);
    assert_eq!(rows[BUTTONS - 1][0]["text"], "거절");
    assert_eq!(rows[BUTTONS - 1][0]["callback_data"], card.value(30));
}

#[tokio::test]
async fn a_card_settled_with_nothing_to_say_is_edited_without_a_trailing_line() {
    let (base, mut requests) =
        mock::serve(vec![(200, r#"{"ok":true,"result":{"message_id":77}}"#)]).await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = TelegramChannel::new(config).expect("made");
    let posted = Posted {
        room: String::from("-100"),
        message: String::from("77"),
    };

    channel
        .settle(posted, Some(log_in_card()), String::new())
        .await
        .expect("settled");

    let edited: Value =
        serde_json::from_str(&requests.recv().await.expect("edit").body).expect("json");
    assert_eq!(edited["text"], log_in_card().text(None, 4096));
}

#[tokio::test]
async fn a_group_is_named_by_its_title_and_the_private_chat_as_direct() {
    let (base, mut requests) = mock::serve(vec![(
        200,
        r#"{"ok":true,"result":{"id":-100,"type":"supergroup","title":"Family"}}"#,
    )])
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = TelegramChannel::new(config).expect("made");

    let family = Some(RoomName::Shared {
        group: None,
        name: String::from("Family"),
        thread: None,
    });
    assert_eq!(channel.room(Place::new("-100/31")).await, family);
    assert_eq!(channel.room(Place::new("-100/32")).await, family);
    assert_eq!(
        channel.room(Place::new(OWNER.to_string())).await,
        Some(RoomName::Direct)
    );
    assert_eq!(
        channel.room(Place::new(OWNER_DIRECT)).await,
        Some(RoomName::Direct)
    );
    let asked = requests.recv().await.expect("asked");
    assert!(asked.head.contains("/getChat"), "{}", asked.head);
    assert!(requests.try_recv().is_err());
}

#[test]
fn a_new_group_title_replaces_the_kept_one() {
    let channel =
        TelegramChannel::new(TelegramConfig::new("123:t", OWNER, only_owner)).expect("made");
    channel.learn_title(&json!({ "id": -100, "type": "group", "title": "Family" }));
    channel.learn_title(&json!({ "id": -100, "type": "group", "title": "Home" }));
    channel.learn_title(&json!({ "id": OWNER, "type": "private", "first_name": "Sora" }));

    let titles = channel.titles.lock().expect("unpoisoned");
    assert_eq!(titles.get(&-100).as_deref(), Some("Home"));
    assert_eq!(titles.get(&OWNER), None);
}

fn with_files(fields: Value) -> Value {
    let mut update = message(OWNER, json!({ "id": OWNER, "type": "private" }), "");
    let sent = update["message"].as_object_mut().expect("an object");
    sent.remove("text");
    for (key, value) in fields.as_object().expect("an object") {
        sent.insert(key.clone(), value.clone());
    }
    update
}

#[test]
fn a_file_or_picture_is_heard_with_its_caption() {
    let photo = with_files(json!({
        "caption": "이거 봐 줘",
        "photo": [
            { "file_id": "small", "file_size": 900, "width": 90, "height": 90 },
            { "file_id": "large", "file_size": 90_000, "width": 1280, "height": 960 },
        ],
    }));
    let heard = read(&photo, OWNER, &bot(), 0).expect("heard");
    assert_eq!(heard.text, "이거 봐 줘");
    assert_eq!(
        heard.files,
        [Sent {
            id: String::from("large"),
            name: String::from("photo.jpg"),
            size: Some(90_000),
        }]
    );

    let gif = with_files(json!({
        "animation": { "file_id": "a", "file_name": "cat.mp4", "file_size": 10 },
        "document": { "file_id": "a", "file_name": "cat.mp4", "file_size": 10 },
    }));
    let heard = read(&gif, OWNER, &bot(), 0).expect("heard");
    assert_eq!(heard.text, "");
    assert_eq!(heard.files.len(), 1);
    assert_eq!(heard.files[0].name, "cat.mp4");

    let voice = with_files(json!({ "voice": { "file_id": "v", "duration": 3 } }));
    let heard = read(&voice, OWNER, &bot(), 0).expect("heard");
    assert_eq!(heard.files[0].name, "voice.ogg");
    assert_eq!(heard.files[0].size, None);

    let sticker = with_files(json!({ "sticker": { "file_id": "s" } }));
    assert_eq!(read(&sticker, OWNER, &bot(), 0), None);
}

#[test]
fn in_a_group_a_caption_must_mention_the_bot() {
    let group = json!({ "id": -100, "type": "supergroup", "title": "팀" });
    let mut photo = message(OWNER, group, "");
    let sent = photo["message"].as_object_mut().expect("an object");
    sent.remove("text");
    sent.insert(String::from("caption"), json!("@dotori_bot 정리해 줘"));
    sent.insert(
        String::from("document"),
        json!({ "file_id": "d", "file_name": "회의록.docx", "file_size": 2048 }),
    );
    let heard = read(&photo, OWNER, &bot(), 0).expect("heard");
    assert_eq!(heard.text, "정리해 줘");
    assert_eq!(heard.files[0].name, "회의록.docx");

    photo["message"]["caption"] = json!("정리해 줘");
    assert_eq!(read(&photo, OWNER, &bot(), 0), None);
}

#[tokio::test]
async fn a_sent_file_is_fetched_and_heard_by_its_path() {
    let work = attachment::test_work();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs();
    let mut update = with_files(json!({
        "caption": "읽어 줘",
        "document": { "file_id": "doc-1", "file_name": "공고문.pdf", "file_size": 13 },
    }));
    update["message"]["date"] = json!(now);
    let updates = json!({ "ok": true, "result": [update] }).to_string();
    let (base, mut requests) = routed(vec![
        (
            "/getMe",
            r#"{"ok":true,"result":{"username":"dotori_bot"}}"#.to_owned(),
        ),
        ("/getUpdates", updates),
        (
            "/getFile",
            r#"{"ok":true,"result":{"file_path":"documents/file_7.pdf"}}"#.to_owned(),
        ),
        ("/file/", String::from("%PDF-1.7 body")),
    ])
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = Arc::new(TelegramChannel::new(config).expect("made"));
    let (tx, mut inbox) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move { running.run(Arc::new(Collect(tx))).await });

    let heard = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("heard");

    assert_eq!(heard.content.as_str(), "읽어 줘");
    let [file] = heard.content.attachments() else {
        panic!("one file, got {:?}", heard.content);
    };
    assert_eq!(
        PathBuf::from(&file.path),
        work.join("attachments").join("공고문.pdf")
    );
    assert_eq!(std::fs::read(&file.path).expect("saved"), b"%PDF-1.7 body");
    let mut asked = Vec::new();
    while let Ok(request) = requests.try_recv() {
        asked.push(request);
    }
    let found = asked
        .iter()
        .find(|request| request.head.contains("/bot123:t/getFile"))
        .expect("asked where the file is");
    assert_eq!(
        serde_json::from_str::<Value>(&found.body).expect("json")["file_id"],
        "doc-1"
    );
    assert!(asked.iter().any(|request| {
        request
            .head
            .starts_with("GET /file/bot123:t/documents/file_7.pdf")
    }));
}

async fn routed(
    routes: Vec<(&'static str, String)>,
) -> (String, mpsc::UnboundedReceiver<mock::Captured>) {
    use tokio::io::AsyncReadExt;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("has address");
    let (tx, rx) = mpsc::unbounded_channel();
    let routes = Arc::new(std::sync::Mutex::new(routes));
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.expect("accepted");
            let routes = Arc::clone(&routes);
            let tx = tx.clone();
            tokio::spawn(async move {
                let mut read = Vec::new();
                let mut buffer = [0u8; 4096];
                let (head, length) = loop {
                    let n = stream.read(&mut buffer).await.expect("readable");
                    read.extend_from_slice(&buffer[..n]);
                    if let Some(end) = read.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&read[..end]).into_owned();
                        let length = head
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())?
                            })
                            .unwrap_or(0);
                        read.drain(..end + 4);
                        break (head, length);
                    }
                };
                while read.len() < length {
                    let n = stream.read(&mut buffer).await.expect("readable");
                    read.extend_from_slice(&buffer[..n]);
                }
                let path = head
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                let _ = tx.send(mock::Captured {
                    head,
                    body: String::from_utf8_lossy(&read).into_owned(),
                });
                let body = {
                    let mut routes = routes.lock().expect("unpoisoned");
                    let at = routes.iter().position(|(part, _)| path.contains(part));
                    at.map(|at| routes.remove(at).1)
                };
                let Some(body) = body else {
                    std::future::pending::<()>().await;
                    return;
                };
                let response = format!(
                    "HTTP/1.1 200 Mock\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (format!("http://{address}"), rx)
}

#[tokio::test]
async fn a_file_past_what_bots_may_fetch_is_named_without_asking_for_it() {
    let channel =
        TelegramChannel::new(TelegramConfig::new("123:t", OWNER, only_owner)).expect("made");

    let (fetched, missed) = files::fetch(vec![channel.offered(Sent {
        id: String::from("big"),
        name: String::from("영상.mp4"),
        size: Some(30 << 20),
    })])
    .await;

    assert!(fetched.is_empty());
    assert_eq!(missed[0].name, "영상.mp4");
    assert_eq!(
        missed[0].reason,
        "Telegram lets bots fetch files only up to 20 MB"
    );
}

fn file_at(name: &str, bytes: &[u8]) -> Attachment {
    let folder = attachment::test_work().join("outbox-telegram");
    std::fs::create_dir_all(&folder).expect("made");
    let path = folder.join(name);
    std::fs::write(&path, bytes).expect("written");
    attachment::describe(&path).expect("described")
}

#[tokio::test]
async fn files_go_after_the_text_and_a_picture_goes_as_a_photo() {
    let (base, mut requests) = mock::serve(vec![
        (200, r#"{"ok":true,"result":{}}"#),
        (200, r#"{"ok":true,"result":{}}"#),
        (
            400,
            r#"{"ok":false,"description":"Bad Request: PHOTO_INVALID_DIMENSIONS"}"#,
        ),
        (200, r#"{"ok":true,"result":{}}"#),
        (200, r#"{"ok":true,"result":{}}"#),
    ])
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = TelegramChannel::new(config).expect("made");
    let png = file_at("chart.png", b"\x89PNG\r\n\x1a\n chart");
    let wide = file_at("wide.png", b"\x89PNG\r\n\x1a\n wide");
    let pdf = file_at("report.pdf", b"%PDF report");

    channel
        .deliver(
            Place::new("-100/31"),
            Content::with_attachments("자료예요", vec![png, wide, pdf]).expect("said"),
        )
        .await
        .expect("sent");

    let text = requests.recv().await.expect("sendRichMessage");
    assert!(text.head.contains("/sendRichMessage"));
    let photo = requests.recv().await.expect("sendPhoto");
    assert!(photo.head.contains("/sendPhoto"));
    assert!(
        photo
            .body
            .contains("name=\"photo\"; filename=\"chart.png\"")
    );
    assert!(photo.body.contains("\"message_id\":31"));
    assert!(photo.body.contains(" chart"));
    let wide = requests.recv().await.expect("sendPhoto");
    assert!(wide.head.contains("/sendPhoto"));
    let as_file = requests.recv().await.expect("sendDocument");
    assert!(as_file.head.contains("/sendDocument"));
    assert!(
        as_file
            .body
            .contains("name=\"document\"; filename=\"wide.png\"")
    );
    let pdf = requests.recv().await.expect("sendDocument");
    assert!(pdf.head.contains("/sendDocument"));
    assert!(
        pdf.body
            .contains("name=\"document\"; filename=\"report.pdf\"")
    );
    assert!(pdf.body.contains("%PDF report"));
}

#[tokio::test]
async fn a_file_larger_than_telegram_takes_is_named_and_not_sent() {
    let (base, mut requests) = mock::serve(vec![(200, r#"{"ok":true,"result":{}}"#)]).await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = TelegramChannel::new(config).expect("made");
    let big = file_at("movie.mp4", b"");
    std::fs::File::options()
        .write(true)
        .open(&big.path)
        .expect("opened")
        .set_len(SENT_MOST + 1)
        .expect("grown");
    let small = file_at("note.txt", b"note");

    let error = channel
        .deliver(
            Place::new(OWNER_DIRECT),
            Content::with_attachments("", vec![big, small]).expect("said"),
        )
        .await
        .expect_err("one did not go");

    assert_eq!(
        error.detail,
        "not sent: movie.mp4 (it is 51 MB, and Telegram takes files up to 50 MB); any other file \
         was sent"
    );
    let sent = requests.recv().await.expect("sendDocument");
    assert!(sent.body.contains("filename=\"note.txt\""));
}

#[tokio::test]
async fn a_photo_that_may_have_gone_is_not_sent_again_as_a_document() {
    let (base, mut requests) =
        mock::serve(vec![(502, r#"{"ok":false,"description":"Bad Gateway"}"#)]).await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = TelegramChannel::new(config).expect("made");
    let png = file_at("chart-once.png", b"\x89PNG\r\n\x1a\n chart");

    let failed = channel
        .deliver(
            Place::new("-100"),
            Content::with_attachments("", vec![png]).expect("said"),
        )
        .await
        .expect_err("the photo did not surely go");

    let photo = requests.recv().await.expect("sendPhoto");
    assert!(photo.head.contains("/sendPhoto"));
    assert!(
        failed.detail.contains("chart-once.png"),
        "{}",
        failed.detail
    );
    assert!(
        !matches!(
            tokio::time::timeout(Duration::from_millis(200), requests.recv()).await,
            Ok(Some(_))
        ),
        "nothing else was sent"
    );
}

#[tokio::test]
async fn an_answer_that_finds_no_connection_goes_out_once_there_is_one() {
    let (base, mut requests) = mock::serve_late(
        Duration::from_millis(300),
        vec![(200, r#"{"ok":true,"result":{}}"#)],
    )
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    let channel = TelegramChannel::new(config).expect("made");

    channel
        .deliver(
            Place::new("42"),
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

async fn heard_of_kept(earlier: Earlier) -> Vec<(String, bool)> {
    let chat = json!({ "id": OWNER, "type": "private" });
    let kept: Vec<Value> = [
        (5, 90, "지운 말"),
        (6, 60, "놓친 말"),
        (7, 50, "들은 말"),
        (8, 0, "방금"),
    ]
    .into_iter()
    .map(|(id, minutes, text)| {
        let mut update = message(OWNER, chat.clone(), text);
        update["message"]["message_id"] = json!(id);
        update["message"]["date"] = json!(
            ago(minutes)
                .duration_since(UNIX_EPOCH)
                .expect("after 1970")
                .as_secs()
        );
        update
    })
    .collect();
    let updates = json!({ "ok": true, "result": kept }).to_string();
    let (base, _requests) = mock::serve(vec![
        (200, r#"{"ok":true,"result":{"username":"dotori_bot"}}"#),
        (200, Box::leak(updates.into_boxed_str())),
    ])
    .await;
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = base;
    config.before = Arc::new(Told(earlier));
    let channel = Arc::new(TelegramChannel::new(config).expect("made"));
    let (tx, mut inbox) = mpsc::unbounded_channel();
    tokio::spawn(async move { channel.run(Arc::new(Collect(tx))).await });
    let mut heard = Vec::new();
    while heard.last().is_none_or(|(text, _)| text != "방금") {
        let message = time::timeout(WAIT, inbox.recv())
            .await
            .expect("in time")
            .expect("heard");
        heard.push((message.content.as_str().to_owned(), message.at.is_some()));
    }
    heard
}

#[tokio::test]
async fn what_telegram_kept_while_dotori_was_off_is_heard_once() {
    let heard = heard_of_kept(Earlier {
        places: vec![(String::from("42"), String::from("42:4"))],
        heard: [String::from("42:7")].into(),
        erased: Some(ago(80)),
        ..Earlier::default()
    })
    .await;

    assert_eq!(
        heard,
        [
            (String::from("놓친 말"), true),
            (String::from("방금"), false)
        ]
    );
}

#[tokio::test]
async fn a_bot_connected_for_the_first_time_hears_nothing_from_before() {
    assert_eq!(
        heard_of_kept(Earlier::default()).await,
        [(String::from("방금"), false)]
    );
}

#[tokio::test]
async fn an_answer_sent_but_never_confirmed_is_not_sent_again() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let mut config = TelegramConfig::new("123:t", OWNER, only_owner);
    config.api_base = format!("http://{}", listener.local_addr().expect("has address"));
    let channel = TelegramChannel::new(config).expect("made");
    let taken = tokio::spawn(async move {
        let mut taken = 0;
        while let Ok(accepted) = time::timeout(Duration::from_secs(2), listener.accept()).await {
            let (mut stream, _) = accepted.expect("accepted");
            let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut [0; 4096]).await;
            taken += 1;
        }
        taken
    });

    channel
        .deliver(Place::new("42"), Content::parse("네").expect("words"))
        .await
        .expect_err("not confirmed");

    assert_eq!(taken.await.expect("ran"), 1);
}
