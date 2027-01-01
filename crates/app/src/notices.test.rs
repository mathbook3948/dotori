use std::sync::Mutex;

use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::llm::Failure;
use dotori_core::message::Incoming;
use dotori_link::form::Closed;
use dotori_link::form::Form;
use dotori_link::window::Hello;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;

use super::*;
use crate::language::Language;
use crate::words::speak;

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Show(String, String, String),
    Withdraw(String),
    WithdrawAll,
}

#[derive(Default)]
struct Recorded(Mutex<Vec<Event>>);

impl Recorded {
    fn take(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.lock().expect("unpoisoned"))
    }

    fn push(&self, event: Event) {
        self.0.lock().expect("unpoisoned").push(event);
    }
}

impl Platform for Recorded {
    fn show(&self, tag: &str, title: &str, body: &str) {
        self.push(Event::Show(tag.into(), title.into(), body.into()));
    }

    fn withdraw(&self, tag: &str) {
        self.push(Event::Withdraw(tag.into()));
    }

    fn withdraw_all(&self) {
        self.push(Event::WithdrawAll);
    }
}

fn watching(watched: bool) -> (Notices, Arc<Recorded>) {
    speak(Language::Korean);
    let platform = Arc::new(Recorded::default());
    let mut notices = Notices::new(Arc::clone(&platform) as Arc<dyn Platform>);
    notices.watched(watched);
    (notices, platform)
}

fn reply(text: &str) -> ToWindow {
    ToWindow::Reply {
        text: text.into(),
        files: Vec::new(),
        at: 0,
        before_card: false,
    }
}

fn ask(id: u64) -> ToWindow {
    ToWindow::Ask {
        id,
        tool: String::from("send_email"),
        input: String::from(r#"{"purpose":"팀에 메일을 보내요","to":"team@example.com"}"#),
        at: 0,
        face: None,
    }
}

fn github() -> Form {
    Form::Secret {
        name: String::from("github"),
        hosts: vec![String::from("api.github.com")],
        login: false,
        commands: false,
        replaces: None,
    }
}

fn form(id: u64) -> ToWindow {
    ToWindow::Form {
        id,
        form: github(),
        at: 0,
        face: None,
    }
}

fn routine(place: &str, who: &str, text: &str) -> ToWindow {
    ToWindow::Traffic {
        channel: String::from(ROUTINE),
        place: place.into(),
        who: who.into(),
        text: text.into(),
        at: 0,
        files: Vec::new(),
        came: None,
        before_card: false,
    }
}

fn shown(tag: &str, title: &str, body: &str) -> Event {
    Event::Show(tag.into(), title.into(), body.into())
}

#[test]
fn a_reply_shows_the_assistants_name_and_its_words_without_markdown() {
    let (mut notices, platform) = watching(false);

    notices.line(&reply(
        "## 일정\n\n- **9시** 회의\n- [문서](https://example.com/a) 읽기\n\n> 인용 `코드`\n\n```rust\nlet x = 1;\n```\n1. 첫째",
    ));

    let name = identity::name();
    assert_eq!(
        platform.take(),
        [shown(
            "reply",
            &name,
            "일정 9시 회의 문서 읽기 인용 코드 let x = 1; 첫째"
        )]
    );
}

#[test]
fn a_long_reply_is_cut_between_graphemes_with_an_ellipsis() {
    let family = "👨‍👩‍👧";
    let text = format!("{}{family}{family}", "가".repeat(BODY_LIMIT - 1));

    let cut = plain(&text);

    assert_eq!(
        cut,
        format!("{}{family}{ELLIPSIS}", "가".repeat(BODY_LIMIT - 1))
    );
    assert_eq!(plain(&"가".repeat(BODY_LIMIT)), "가".repeat(BODY_LIMIT));
}

#[test]
fn a_burst_of_replies_is_one_notification_that_the_last_one_replaces() {
    let (mut notices, platform) = watching(false);

    notices.line(&reply("하나"));
    notices.line(&reply("둘"));

    let name = identity::name();
    assert_eq!(
        platform.take(),
        [shown("reply", &name, "하나"), shown("reply", &name, "둘")],
        "the same tag, so the platform replaces the first"
    );
    notices.watched(true);
    assert_eq!(platform.take(), [Event::WithdrawAll]);
}

#[test]
fn nothing_is_shown_while_the_owner_watches_and_what_was_shown_is_taken_back() {
    let (mut notices, platform) = watching(true);
    notices.line(&reply("보고 계실 때"));
    notices.line(&ask(1));
    assert_eq!(platform.take(), []);

    notices.watched(false);
    notices.line(&reply("자리를 비우셨을 때"));
    notices.line(&ask(2));
    assert_eq!(platform.take().len(), 2);

    notices.watched(true);
    assert_eq!(platform.take(), [Event::WithdrawAll]);
    notices.watched(true);
    assert_eq!(platform.take(), [], "nothing is left to take back");
}

#[test]
fn a_card_that_waits_is_shown_as_its_card_is_titled_and_taken_back_once_it_ends() {
    let (mut notices, platform) = watching(false);

    notices.line(&ask(7));
    notices.line(&form(8));

    assert_eq!(
        platform.take(),
        [
            shown("ask:7", asked::title("send_email"), "팀에 메일을 보내요"),
            shown("form:8", &asked::form_title(&github()), ""),
        ]
    );
    notices.line(&ToWindow::Decided { id: 7, ok: true });
    notices.line(&ToWindow::FormClosed {
        id: 8,
        closed: Closed::Kept,
        said: None,
    });
    notices.line(&ToWindow::Lapsed { id: 7 });
    assert_eq!(
        platform.take(),
        [
            Event::Withdraw("ask:7".into()),
            Event::Withdraw("form:8".into())
        ],
        "a card that is not shown is not taken back"
    );
}

#[test]
fn a_card_the_owner_answered_in_time_never_shows() {
    let (mut notices, platform) = watching(false);

    notices.line(&ToWindow::Decided { id: 3, ok: false });

    assert_eq!(platform.take(), []);
}

#[test]
fn a_failure_says_what_the_failure_card_says() {
    let (mut notices, platform) = watching(false);

    notices.line(&ToWindow::ModelFailed {
        failure: Failure::Key,
        detail: String::from("401"),
        at: 0,
    });

    assert_eq!(
        platform.take(),
        [shown(
            "reply",
            &identity::name(),
            (words().chat.failure_reason)(Failure::Key)
        )]
    );
}

#[test]
fn a_routine_result_is_shown_under_the_routine_s_name_without_its_delivery_tag() {
    let (mut notices, platform) = watching(false);

    notices.line(&routine(
        "아침 브리핑",
        "dotori",
        "<routine_delivery>chat</routine_delivery>\n오늘은 **맑아요**",
    ));
    notices.line(&routine("아침 브리핑", "someone", "다른 사람의 말"));
    notices.line(&ToWindow::Traffic {
        channel: String::from("slack"),
        place: String::from("C1"),
        who: String::from("dotori"),
        text: String::from("슬랙 답"),
        at: 0,
        files: Vec::new(),
        came: None,
        before_card: false,
    });

    assert_eq!(
        platform.take(),
        [shown("routine:아침 브리핑", "아침 브리핑", "오늘은 맑아요")]
    );
}

#[test]
fn a_topic_reads_back_from_its_tag() {
    for topic in [
        Topic::Reply,
        Topic::Ask(7),
        Topic::Form(0),
        Topic::Routine(String::from("a:b c")),
    ] {
        assert_eq!(Topic::parse(&topic.tag()), Some(topic));
    }
    assert_eq!(Topic::parse("ask:x"), None);
    assert_eq!(Topic::parse("other:1"), None);
}

struct Nobody;

impl Inbox for Nobody {
    fn push(&self, _: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn a_click_opens_the_window_at_what_the_notification_was_about() {
    let (app, address) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let running = Arc::clone(&app);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Nobody)).await;
    });
    let stream = address.dial().await.expect("dialed");
    let (read, mut write) = stream.into_split();
    let hello = serde_json::to_string(&Hello::default()).expect("json");
    write
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .expect("sent");
    let mut lines = tokio::io::BufReader::new(read).lines();
    loop {
        let line = lines.next_line().await.expect("read").expect("a line");
        if matches!(serde_json::from_str(&line), Ok(ToWindow::Live { .. })) {
            break;
        }
    }
    click(&app, "ask:7");
    assert_eq!(revealed(&mut lines).await, Some(Spot::Ask { id: 7 }));
    click(&app, "form:2");
    assert_eq!(revealed(&mut lines).await, Some(Spot::Form { id: 2 }));
    click(&app, "reply");
    assert_eq!(revealed(&mut lines).await, Some(Spot::End));
    click(&app, "routine:아침 브리핑");
    assert_eq!(revealed(&mut lines).await, Some(Spot::End));
    click(&app, "nonsense");
    assert_eq!(revealed(&mut lines).await, None);
}

async fn revealed(
    lines: &mut tokio::io::Lines<tokio::io::BufReader<tokio::net::tcp::OwnedReadHalf>>,
) -> Option<Spot> {
    revealed_with_topic(lines).await.map(|(spot, _)| spot)
}

async fn revealed_with_topic(
    lines: &mut tokio::io::Lines<tokio::io::BufReader<tokio::net::tcp::OwnedReadHalf>>,
) -> Option<(Spot, Option<String>)> {
    loop {
        let line = tokio::time::timeout(std::time::Duration::from_secs(2), lines.next_line())
            .await
            .ok()?
            .expect("read")
            .expect("a line");
        match serde_json::from_str(&line) {
            Ok(ToWindow::Reveal { at, topic }) => return Some((at, topic)),
            Ok(ToWindow::Working { .. }) => {}
            other => panic!("not a reveal: {other:?}"),
        }
    }
}

#[tokio::test]
async fn topic_notifications_encode_topic_in_tag_and_reveal_that_topic_on_click() {
    let (mut notices, platform) = watching(false);
    notices.line_in(Some("work"), &reply("업무 답변"));
    notices.line_in(Some("work"), &ask(9));
    notices.line_in(Some("work"), &ToWindow::Decided { id: 9, ok: true });
    let name = identity::name();
    assert_eq!(
        platform.take(),
        [
            shown("topic:work:reply", &name, "업무 답변"),
            shown("ask:9", asked::title("send_email"), "팀에 메일을 보내요"),
            Event::Withdraw(String::from("ask:9")),
        ]
    );
    assert_eq!(
        parse_tag("topic:work:reply"),
        Some((Some(String::from("work")), Topic::Reply))
    );
    assert_eq!(parse_tag("topic::reply"), None);

    let (app, door) = AppChannel::bind().expect("bind");
    let app = Arc::new(app);
    let _channel = tokio::spawn({
        let app = Arc::clone(&app);
        async move {
            let _ = app.run(Arc::new(Nobody)).await;
        }
    });
    let stream = door.dial().await.expect("dial");
    let (read, mut write) = stream.into_split();
    let hello = serde_json::to_string(&Hello::default()).expect("json");
    write
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .expect("sent");
    let mut lines = tokio::io::BufReader::new(read).lines();
    loop {
        let line = lines.next_line().await.expect("read").expect("a line");
        if matches!(serde_json::from_str(&line), Ok(ToWindow::Live { .. })) {
            break;
        }
    }
    click(&app, "ask:9");
    assert_eq!(
        revealed_with_topic(&mut lines).await,
        Some((Spot::Ask { id: 9 }, None))
    );
}

#[test]
fn watching_one_topic_still_notifies_other_topics_and_withdraws_selectively() {
    let (mut notices, platform) = watching(false);
    notices.line_if_unwatched(None, &reply("기본 답"), true);
    notices.line_if_unwatched(Some("work"), &reply("업무 답"), false);
    notices.line_if_unwatched(Some("home"), &reply("집 답"), false);
    let name = identity::name();
    assert_eq!(
        platform.take(),
        [
            shown("topic:work:reply", &name, "업무 답"),
            shown("topic:home:reply", &name, "집 답"),
        ]
    );

    notices.withdraw_watched(|topic, _| topic == Some("work"));
    assert_eq!(
        platform.take(),
        [Event::Withdraw(String::from("topic:work:reply"))]
    );

    notices.withdraw_watched(|topic, _| topic == Some("home"));
    assert_eq!(platform.take(), [Event::WithdrawAll]);
}

#[test]
fn a_channels_card_seen_in_the_default_conversation_is_withdrawn_and_its_reply_stays() {
    let (mut notices, platform) = watching(false);
    notices.line_if_unwatched(Some("work"), &reply("업무 답"), false);
    notices.line_if_unwatched(Some("work"), &ask(9), false);
    platform.take();

    notices.withdraw_watched(|_, topic| topic.in_main());

    assert_eq!(platform.take(), [Event::Withdraw(String::from("ask:9"))]);
}

fn passed(place: &str, text: &str) -> ToWindow {
    ToWindow::Traffic {
        channel: String::from("topic"),
        place: String::from(place),
        who: String::from("dotori"),
        text: String::from(text),
        at: 1,
        files: Vec::new(),
        came: None,
        before_card: false,
    }
}

#[test]
fn a_channels_answer_notifies_once_though_dotori_tells_it_again() {
    let (mut notices, platform) = watching(false);
    notices.line_in(
        Some("work"),
        &passed("req:default:work:1", "배포를 마쳤어요"),
    );
    notices.line_in(None, &passed("reply:work", "개발에서 배포를 마쳤대요"));
    let name = identity::name();
    assert_eq!(
        platform.take(),
        [shown("reply", &name, "배포를 마쳤어요")],
        "pressing it opens the default conversation"
    );
    notices.withdraw_watched(|chat_topic, _| chat_topic.is_none());
    assert_eq!(platform.take(), [Event::WithdrawAll]);

    let mut file = passed("req:default:work:1", "");
    if let ToWindow::Traffic { files, .. } = &mut file {
        files.push(String::from("/home/me/report.pdf"));
    }
    notices.line_in(Some("work"), &file);
    assert_eq!(platform.take(), [shown("reply", &name, "report.pdf")]);

    notices.line_in(Some("home"), &passed("reply:work", "배포를 마쳤대요"));
    assert_eq!(
        platform.take(),
        [shown("topic:home:reply", &name, "배포를 마쳤대요")]
    );
}
