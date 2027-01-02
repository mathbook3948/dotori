use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::channel::InboxClosedError;
use dotori_core::lock::locked;
use dotori_core::message::Address;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::away;
use dotori_link::hex;
use dotori_link::notice::Preview;
use dotori_link::notice::Pusher;
use dotori_link::seal;
use dotori_link::window::AskedPage;
use dotori_link::window::Carried;
use dotori_link::window::FactPage;
use dotori_link::window::FactRow;
use dotori_link::window::Finds;
use dotori_link::window::FromWindow;
use dotori_link::window::Glance;
use dotori_link::window::Glimpse;
use dotori_link::window::Hello;
use dotori_link::window::Hit;
use dotori_link::window::KeptFile;
use dotori_link::window::KnownPcs;
use dotori_link::window::Mark;
use dotori_link::window::MemoryList;
use dotori_link::window::PastLine;
use dotori_link::window::PastRun;
use dotori_link::window::RoutineList;
use dotori_link::window::RoutineRow;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;
use dotori_link::window::SiteIcon;
use dotori_link::window::SkillList;
use dotori_link::window::SkillPage;
use dotori_link::window::SkillRow;
use dotori_link::window::Toward;
use dotori_link::window::UsageReport;
use dotori_link::window::UsageSpan;
use dotori_link::window::Welcome;
use dotori_link::wire;
use dotori_secret::Secret;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::io::Lines;
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::mpsc;
use tokio::time;

use super::serving::send;
use super::*;
use crate::peer::Peer;
use crate::peer::hub;
use crate::peer::hub::Keep;
use dotori_core::clock::now_ms;
use dotori_core::message::Content;

const WAIT: Duration = Duration::from_secs(5);

struct Collect(mpsc::UnboundedSender<Incoming>);

impl Inbox for Collect {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let _ = self.0.send(incoming);
        Box::pin(async { Ok(()) })
    }
}

async fn start() -> (Arc<AppChannel>, Door, mpsc::UnboundedReceiver<Incoming>) {
    start_telling_every(STILL).await
}

async fn start_telling_every(
    still: Duration,
) -> (Arc<AppChannel>, Door, mpsc::UnboundedReceiver<Incoming>) {
    let (mut channel, address) = AppChannel::bind().expect("bound");
    channel.still = still;
    let channel = Arc::new(channel);
    let (tx, rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });
    (channel, address, rx)
}

struct Window {
    lines: Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
}

impl Window {
    async fn open(door: &Door) -> Self {
        Self::greet(door, Hello::default()).await
    }

    async fn greet(door: &Door, hello: Hello) -> Self {
        let stream = door.dial().await.expect("dialed");
        let (read, write) = stream.into_split();
        let mut window = Self {
            lines: BufReader::new(read).lines(),
            write,
        };
        let hello = serde_json::to_string(&hello).expect("json");
        send(&mut window.write, &hello).await.expect("sent");
        window
    }

    async fn say(&mut self, text: &str) {
        let line = serde_json::to_string(&FromWindow::Say {
            quote: None,
            files: Vec::new(),
            carried: Vec::new(),
            text: text.to_owned(),
            id: None,
            topic: None,
        })
        .expect("json");
        send(&mut self.write, &line).await.expect("sent");
    }

    async fn next(&mut self) -> Option<ToWindow> {
        loop {
            match self.next_raw().await? {
                ToWindow::Live { .. } | ToWindow::Working { .. } => continue,
                event => return Some(event),
            }
        }
    }

    async fn next_raw(&mut self) -> Option<ToWindow> {
        let line = time::timeout(WAIT, self.lines.next_line())
            .await
            .expect("in time")
            .ok()??;
        Some(serde_json::from_str(&line).expect("event"))
    }

    async fn next_untimed(&mut self) -> Option<ToWindow> {
        self.next().await.map(untimed)
    }
}

fn untimed(line: ToWindow) -> ToWindow {
    match line {
        ToWindow::Owner {
            text, files, quote, ..
        } => ToWindow::Owner {
            text,
            files,
            quote,
            at: 0,
        },
        ToWindow::Reply { text, .. } => ToWindow::Reply {
            files: Vec::new(),
            text,
            at: 0,
            before_card: false,
        },
        ToWindow::Traffic {
            channel,
            place,
            who,
            text,
            ..
        } => ToWindow::Traffic {
            channel,
            place,
            who,
            text,
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        },
        other => other,
    }
}

#[tokio::test]
async fn what_the_owner_writes_reaches_the_inbox_and_every_window() {
    let (_channel, address, mut inbox) = start().await;
    let mut first = Window::open(&address).await;
    let mut second = Window::open(&address).await;
    time::sleep(Duration::from_millis(50)).await;

    first.say("hello").await;

    let incoming = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.content.as_str(), "hello");
    assert_eq!(incoming.place.as_str(), MAIN);
    assert_eq!(incoming.sender_id.as_str(), OWNER);
    let echo = ToWindow::Owner {
        quote: None,
        text: String::from("hello"),
        files: Vec::new(),
        at: 0,
    };
    assert_eq!(first.next_untimed().await, Some(echo.clone()));
    assert_eq!(second.next_untimed().await, Some(echo));
}

#[tokio::test]
async fn a_long_text_the_owner_pastes_reaches_the_inbox_like_a_short_one() {
    let (_channel, address, mut inbox) = start().await;
    let mut window = Window::open(&address).await;
    let pasted = "a line of a long log, ".repeat(20_000) + "and its end";
    assert!(pasted.len() > 256 * 1024);

    window.say(&pasted).await;

    let incoming = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert!(
        incoming.content.as_str() == pasted,
        "{} bytes arrived of {}",
        incoming.content.as_str().len(),
        pasted.len()
    );
    window.say("after").await;
    let after = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("the window is still connected");
    assert_eq!(after.content.as_str(), "after");
}

#[tokio::test]
async fn a_window_on_this_pc_cannot_carry_files_over() {
    let (_channel, address, mut inbox) = start().await;
    let mut window = Window::open(&address).await;
    let line = serde_json::to_string(&FromWindow::Say {
        quote: None,
        files: Vec::new(),
        carried: vec![Carried {
            name: String::from("note.txt"),
            data: String::from("aGk="),
            id: String::new(),
        }],
        text: String::from("carried"),
        id: None,
        topic: None,
    })
    .expect("json");
    send(&mut window.write, &line).await.expect("sent");

    let incoming = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.content.as_str(), "carried");
    assert!(incoming.content.attachments().is_empty());
}

#[tokio::test]
async fn replies_and_traffic_reach_windows_and_a_late_window_gets_the_backlog() {
    let (channel, address, _inbox) = start().await;

    channel
        .deliver(Place::new(MAIN), Content::parse("hi there").expect("words"))
        .await
        .expect("delivered");
    channel
        .show(Traffic {
            address: Address {
                channel: ChannelId::parse("slack").expect("valid"),
                place: Place::new("C1"),
            },
            who: String::from("Alice"),
            text: String::from("ping"),
            topic: None,
            files: Vec::new(),
            before_card: false,
        })
        .await
        .expect("shown");
    let mut late = Window::open(&address).await;

    assert_eq!(
        late.next_raw().await.map(untimed),
        Some(ToWindow::Reply {
            files: Vec::new(),
            text: String::from("hi there"),
            at: 0,
            before_card: false,
        })
    );
    assert_eq!(
        late.next_raw().await.map(untimed),
        Some(ToWindow::Traffic {
            channel: String::from("slack"),
            place: String::from("C1"),
            who: String::from("Alice"),
            text: String::from("ping"),
            at: 0,
            files: Vec::new(),
            came: None,
            before_card: false,
        })
    );
    assert_eq!(
        late.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(late.next_raw().await, Some(ToWindow::Live { .. })));
}

#[tokio::test]
async fn windows_hear_when_dotori_starts_and_stops_working() {
    let (channel, address, _inbox) = start().await;
    channel.working(None, true);
    let mut window = Window::open(&address).await;

    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Working { busy: true })
    );
    let before = dotori_core::clock::now_ms();
    let Some(ToWindow::Live { at }) = window.next_raw().await else {
        panic!("the backlog did not end");
    };
    assert!(at >= before - 60_000 && at <= dotori_core::clock::now_ms());

    channel.working(None, false);
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
}

fn pc(key: &str) -> Answerer {
    Answerer::Pc(key.to_owned())
}

#[tokio::test]
async fn work_shows_as_the_pc_that_answers_now_told_it_in_whichever_order_they_come() {
    let (channel, _address, _inbox) = start().await;
    channel.working(None, true);
    assert!(channel.is_working(None), "alone, this PC answers");

    channel.working_elsewhere("first", None, true);
    channel.answerer_changed(pc("first"));
    assert!(channel.is_working(None), "told before the PC was named");

    channel.answerer_changed(pc("second"));
    assert!(!channel.is_working(None), "another PC answers now");
    channel.working_elsewhere("first", None, true);
    assert!(!channel.is_working(None), "a late word of the PC before");
    channel.working_elsewhere("second", None, true);
    assert!(channel.is_working(None));

    channel.answerer_changed(Answerer::Nobody);
    assert!(!channel.is_working(None), "no PC answers");
    channel.answerer_changed(pc("second"));
    assert!(channel.is_working(None), "the same PC answers again");

    channel.answerer_changed(Answerer::Here);
    assert!(
        !channel.is_working(None),
        "what this PC told before it lost its turn"
    );
    channel.working(None, true);
    assert!(channel.is_working(None));
}

fn persona(name: &str) -> Persona {
    Persona {
        name: name.to_owned(),
        language: String::from("ko"),
        kind: String::from("acorn"),
        texture: String::from("plain"),
        body: String::from("acorn"),
        top: String::from("bark"),
        theme: String::from("acorn"),
        look: String::from("system"),
    }
}

#[tokio::test]
async fn a_window_hears_the_assistant_as_it_joins_and_again_once_it_changes() {
    let (channel, address, _inbox) = start().await;
    channel.persona(persona("밤톨"));
    let mut window = Window::open(&address).await;

    assert_eq!(
        window.next().await,
        Some(ToWindow::Persona {
            persona: persona("밤톨")
        })
    );

    channel.persona(persona("밤톨"));
    channel.persona(persona("도토리"));
    assert_eq!(
        window.next().await,
        Some(ToWindow::Persona {
            persona: persona("도토리")
        }),
        "the same assistant is not told twice"
    );
}

#[tokio::test]
async fn windows_hear_again_whether_dotori_works_while_nothing_changes() {
    let (channel, address, _inbox) = start_telling_every(Duration::from_millis(50)).await;
    channel.working(None, true);
    let mut window = Window::open(&address).await;
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Working { busy: true })
    );
    assert!(matches!(
        window.next_raw().await,
        Some(ToWindow::Live { .. })
    ));

    for _ in 0..2 {
        assert_eq!(
            window.next_raw().await,
            Some(ToWindow::Working { busy: true })
        );
    }
}

#[tokio::test]
async fn a_window_that_names_its_build_is_welcomed_with_the_daemons_first() {
    let (_channel, address, _inbox) = start().await;
    let mut window = Window::greet(
        &address,
        Hello {
            build: Some(build().to_owned()),
            quit: false,
        },
    )
    .await;

    let first = window
        .lines
        .next_line()
        .await
        .expect("read")
        .expect("a line");
    assert_eq!(
        serde_json::from_str::<Welcome>(&first).expect("a welcome"),
        Welcome {
            build: build().to_owned()
        }
    );
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
}

#[tokio::test]
async fn a_window_of_another_build_is_told_the_daemons_and_hung_up_on() {
    let (channel, address, _inbox) = start().await;
    channel
        .deliver(Place::new(MAIN), Content::parse("private").expect("words"))
        .await
        .expect("delivered");
    let mut window = Window::greet(
        &address,
        Hello {
            build: Some(String::from("another")),
            quit: false,
        },
    )
    .await;

    let first = window
        .lines
        .next_line()
        .await
        .expect("read")
        .expect("a line");
    assert_eq!(
        serde_json::from_str::<Welcome>(&first)
            .expect("a welcome")
            .build,
        build()
    );
    assert_eq!(window.next_raw().await, None);
}

#[tokio::test]
async fn a_window_that_cannot_prove_the_secret_never_gets_in() {
    let (channel, address, mut inbox) = start().await;
    channel
        .deliver(Place::new(MAIN), Content::parse("private").expect("words"))
        .await
        .expect("delivered");
    let guess = Door {
        secret: Secret::from("guess"),
        ..address
    };

    assert!(guess.dial().await.is_err());
    assert!(inbox.try_recv().is_err());
}

#[tokio::test]
async fn message_ids_never_repeat() {
    let (channel, _address, _inbox) = start().await;

    let words =
        |text| channel.incoming(None, Content::parse(text).expect("words"), None, None, None);

    assert_ne!(words("one").id, words("two").id);
}

#[tokio::test]
async fn quitting_tells_every_window_last_and_ends_once_each_connection_has() {
    let (channel, address, _inbox) = start().await;
    let mut first = Window::open(&address).await;
    let mut second = Window::open(&address).await;
    assert_eq!(
        first.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert_eq!(
        second.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );

    time::timeout(WAIT, channel.quit())
        .await
        .expect("every window was told");

    for window in [&mut first, &mut second] {
        let mut heard = Vec::new();
        while let Some(event) = window.next_raw().await {
            heard.push(event);
        }
        assert_eq!(heard.last(), Some(&ToWindow::Quitting), "{heard:?}");
    }
}

#[tokio::test]
async fn a_window_that_connects_while_dotori_quits_is_told_at_once() {
    let (channel, address, _inbox) = start().await;
    time::timeout(WAIT, channel.quit())
        .await
        .expect("no window to tell");

    let mut window = Window::open(&address).await;

    assert_eq!(window.next_raw().await, Some(ToWindow::Quitting));
    assert_eq!(window.next_raw().await, None);
}

#[tokio::test]
async fn a_window_yet_to_say_hello_is_told_that_dotori_quits() {
    let (channel, address, _inbox) = start().await;
    let stream = address.dial().await.expect("dialed");
    let (read, _write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    time::sleep(Duration::from_millis(50)).await;

    time::timeout(WAIT, channel.quit()).await.expect("told");

    let line = time::timeout(WAIT, lines.next_line())
        .await
        .expect("in time")
        .expect("read")
        .expect("a line");
    assert_eq!(
        serde_json::from_str::<ToWindow>(&line).expect("event"),
        ToWindow::Quitting
    );
}

#[tokio::test]
async fn an_endless_hello_is_hung_up_on() {
    let (_channel, address, _inbox) = start().await;
    let stream = address.dial().await.expect("dialed");
    let (read, mut write) = stream.into_split();
    let flood = vec![b'x'; 300 * 1024];

    let _ = write.write_all(&flood).await;

    let mut lines = BufReader::new(read).lines();
    let ended = time::timeout(WAIT, lines.next_line())
        .await
        .expect("in time");
    assert!(matches!(ended, Ok(None) | Err(_)));
}

#[test]
fn the_secret_never_shows_in_debug_output() {
    let (channel, door) = AppChannel::bind().expect("bound");

    assert!(!format!("{channel:?}").contains(door.secret.expose().as_str()));
}

#[tokio::test]
async fn a_line_keeps_the_time_it_was_first_shown_and_an_old_line_has_none() {
    let (channel, address, _inbox) = start().await;
    follow_main(&channel);
    let before = now_ms();
    channel
        .deliver(Place::new(MAIN), Content::parse("now").expect("words"))
        .await
        .expect("delivered");
    channel.show_line(
        None,
        r#"{"kind":"reply","text":"elsewhere","at":1700000000000}"#,
        "main",
        "r1",
        1,
    );
    channel.show_line(
        None,
        r#"{"kind":"owner","text":"from an older dotori"}"#,
        "main",
        "r1",
        2,
    );
    let mut window = Window::open(&address).await;

    let Some(ToWindow::Reply { at, .. }) = window.next().await else {
        panic!("a reply first");
    };
    assert!((before..=now_ms()).contains(&at));
    assert_eq!(
        window.next().await,
        Some(ToWindow::Reply {
            files: Vec::new(),
            text: String::from("elsewhere"),
            at: 1_700_000_000_000,
            before_card: false,
        })
    );
    assert_eq!(
        window.next().await,
        Some(ToWindow::Owner {
            quote: None,
            text: String::from("from an older dotori"),
            files: Vec::new(),
            at: 0,
        })
    );
}

#[tokio::test]
async fn lines_from_before_a_start_come_first_and_stay_on_this_pc() {
    let (channel, address, _inbox) = start().await;
    let mut published = channel.published();
    channel
        .deliver(Place::new(MAIN), Content::parse("now").expect("words"))
        .await
        .expect("delivered");
    channel.show_earlier(
        None,
        &[
            ToWindow::Owner {
                quote: None,
                text: String::from("yesterday"),
                files: Vec::new(),
                at: 1,
            },
            ToWindow::Reply {
                files: Vec::new(),
                text: String::from("answered"),
                at: 2,
                before_card: false,
            },
        ],
    );
    let mut window = Window::open(&address).await;

    assert_eq!(
        window.next().await,
        Some(ToWindow::Owner {
            quote: None,
            text: String::from("yesterday"),
            files: Vec::new(),
            at: 1,
        })
    );
    assert_eq!(
        window.next().await,
        Some(ToWindow::Reply {
            files: Vec::new(),
            text: String::from("answered"),
            at: 2,
            before_card: false,
        })
    );
    assert!(matches!(
        window.next_untimed().await,
        Some(ToWindow::Reply { text, .. }) if text == "now"
    ));
    assert!(
        published
            .recv()
            .await
            .expect("published")
            .line
            .contains("now")
    );
    assert!(published.try_recv().is_err());
}

#[tokio::test]
async fn connections_that_prove_nothing_never_take_a_windows_place() {
    let (_channel, address, mut inbox) = start().await;
    let mut silent = Vec::new();
    for _ in 0..WINDOWS * 2 {
        silent.push(
            TcpStream::connect(("127.0.0.1", address.port))
                .await
                .expect("connected"),
        );
    }

    let mut owner = Window::open(&address).await;
    owner.say("still here").await;

    let heard = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("heard");
    assert_eq!(heard.content.as_str(), "still here");
}

#[tokio::test]
async fn connections_past_the_limit_are_hung_up_on_and_the_owner_still_gets_in_later() {
    let (_channel, address, mut inbox) = start().await;
    let mut held = Vec::new();
    for _ in 0..WINDOWS {
        held.push(address.dial().await.expect("dialed"));
    }
    time::sleep(Duration::from_millis(200)).await;

    let mut turned_away = Window::open(&address).await;
    turned_away.say("hello?").await;
    assert_eq!(turned_away.next().await, None);

    drop(held);
    time::sleep(Duration::from_millis(200)).await;
    let mut owner = Window::open(&address).await;
    owner.say("now").await;
    let heard = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("heard");
    assert_eq!(heard.content.as_str(), "now");
}

#[tokio::test]
async fn a_window_asks_to_erase_a_fact_without_saying_it_to_the_agent() {
    let (channel, address, mut inbox) = start().await;
    let mut forgets = channel.forgets();
    let mut window = Window::open(&address).await;
    let line = serde_json::to_string(&FromWindow::ForgetFact {
        id: String::from("0193"),
    })
    .expect("json");
    send(&mut window.write, &line).await.expect("sent");

    let id = time::timeout(WAIT, forgets.recv())
        .await
        .expect("in time")
        .expect("asked");
    assert_eq!(id, "0193");
    assert!(
        time::timeout(Duration::from_millis(100), inbox.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn what_the_owner_types_on_a_form_reaches_the_daemon_and_never_the_agent() {
    let (channel, address, mut inbox) = start().await;
    let mut fills = channel.fills();
    let mut window = Window::open(&address).await;
    let values = BTreeMap::from([(String::from("value"), Secret::from("tok-123"))]);
    let line = serde_json::to_string(&FromWindow::Fill {
        id: 4,
        values: Some(values.clone()),
    })
    .expect("json");
    send(&mut window.write, &line).await.expect("sent");

    let filled = time::timeout(WAIT, fills.recv())
        .await
        .expect("in time")
        .expect("filled");
    assert_eq!(filled, (4, Some(values)));
    assert!(
        time::timeout(Duration::from_millis(100), inbox.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_failure_and_a_retry_reach_windows_and_a_late_window_gets_the_backlog() {
    let (channel, address, _inbox) = start().await;
    let mut window = Window::open(&address).await;

    channel.failed(None, Failure::Busy, String::from("overloaded"), None);
    channel.retried(None);

    let Some(ToWindow::ModelFailed {
        failure,
        detail,
        at,
    }) = window.next().await
    else {
        panic!("a failure first");
    };
    assert_eq!((failure, detail.as_str()), (Failure::Busy, "overloaded"));
    assert!(at > 0);
    assert_eq!(window.next().await, Some(ToWindow::Retried));
    let mut late = Window::open(&address).await;
    assert!(matches!(
        late.next_raw().await,
        Some(ToWindow::ModelFailed { .. })
    ));
    assert_eq!(late.next_raw().await, Some(ToWindow::Retried));
}

#[test]
fn a_failure_is_written_with_its_cause_in_snake_case() {
    let line = serde_json::to_string(&ToWindow::ModelFailed {
        failure: Failure::Unreachable,
        detail: String::from("offline"),
        at: 5,
    })
    .expect("json");

    assert_eq!(
        line,
        r#"{"kind":"model_failed","failure":"unreachable","detail":"offline","at":5}"#
    );
    assert_eq!(
        serde_json::to_string(&FromWindow::Retry { topic: None }).expect("json"),
        r#"{"kind":"retry"}"#
    );
}

#[tokio::test]
async fn a_window_asks_to_try_again_without_saying_it_to_the_agent() {
    let (channel, address, mut inbox) = start().await;
    let mut retries = channel.retries();
    let mut window = Window::open(&address).await;
    let line = serde_json::to_string(&FromWindow::Retry { topic: None }).expect("json");
    send(&mut window.write, &line).await.expect("sent");

    time::timeout(WAIT, retries.recv())
        .await
        .expect("in time")
        .expect("asked");

    assert!(
        time::timeout(Duration::from_millis(100), inbox.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_window_asks_to_stop_a_job_without_saying_it_to_the_agent() {
    let (channel, address, mut inbox) = start().await;
    let mut job_stops = channel.job_stops();
    let mut window = Window::open(&address).await;
    let line = serde_json::to_string(&FromWindow::StopJob {
        id: String::from("job-1"),
    })
    .expect("json");
    assert_eq!(line, r#"{"kind":"stop_job","id":"job-1"}"#);
    send(&mut window.write, &line).await.expect("sent");

    let id = time::timeout(WAIT, job_stops.recv())
        .await
        .expect("in time")
        .expect("asked");
    assert_eq!(id, "job-1");
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(
        window.next_raw().await,
        Some(ToWindow::Live { .. })
    ));
    channel.job_stop_failed(String::from("job-1"));
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::JobStopFailed {
            id: String::from("job-1"),
        })
    );
    assert!(
        time::timeout(Duration::from_millis(100), inbox.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_ask_to_quit_is_answered_once_dotori_quits_and_never_reaches_the_agent() {
    let (channel, address, mut inbox) = start().await;
    let asked = channel.quit_asked();
    let mut asking = Window::greet(
        &address,
        Hello {
            build: None,
            quit: true,
        },
    )
    .await;

    time::timeout(WAIT, asked).await.expect("asked in time");
    let quitting = tokio::spawn({
        let channel = Arc::clone(&channel);
        async move { channel.quit().await }
    });

    assert_eq!(asking.next_raw().await, Some(ToWindow::Quitting));
    assert_eq!(asking.next_raw().await, None);
    time::timeout(WAIT, quitting)
        .await
        .expect("quit in time")
        .expect("quit");
    assert!(
        time::timeout(Duration::from_millis(100), inbox.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_ask_to_quit_gets_no_backlog_however_long_it_is() {
    let (channel, address, _inbox) = start().await;
    let long = "x".repeat(2000);
    let earlier: Vec<ToWindow> = (0..BACKLOG as i64)
        .map(|at| ToWindow::Reply {
            files: Vec::new(),
            text: long.clone(),
            at,
            before_card: false,
        })
        .collect();
    channel.show_earlier(None, &earlier);
    let asked = channel.quit_asked();
    let mut asking = Window::greet(
        &address,
        Hello {
            build: None,
            quit: true,
        },
    )
    .await;

    time::timeout(WAIT, asked).await.expect("asked in time");
    tokio::spawn({
        let channel = Arc::clone(&channel);
        async move { channel.quit().await }
    });
    assert_eq!(asking.next_raw().await, Some(ToWindow::Quitting));
}

#[tokio::test]
async fn a_try_from_somewhere_other_than_a_window_is_heard_like_a_windows() {
    let (channel, _address, _inbox) = start().await;
    let mut retries = channel.retries();

    channel.retry(None);

    assert_eq!(
        time::timeout(WAIT, retries.recv()).await.expect("in time"),
        Some(None)
    );
}

#[tokio::test]
async fn a_failure_shown_on_another_pc_reaches_the_windows_here() {
    let (channel, address, _inbox) = start().await;
    follow_main(&channel);
    channel.show_line(
        None,
        r#"{"kind":"model_failed","failure":"key","detail":"no","at":1}"#,
        "main",
        "r1",
        1,
    );
    channel.show_line(None, r#"{"kind":"retried"}"#, "main", "r1", 2);
    let mut window = Window::open(&address).await;

    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::ModelFailed {
            failure: Failure::Key,
            detail: String::from("no"),
            at: 1,
        })
    );
    assert_eq!(window.next_raw().await, Some(ToWindow::Retried));
}

fn home(name: &str) -> Option<RoomName> {
    Some(RoomName::Shared {
        group: Some(String::from("Home")),
        name: name.to_owned(),
        thread: None,
    })
}

fn general(place: &str, name: &str) -> ToWindow {
    ToWindow::Named {
        channel: String::from("discord"),
        place: place.to_owned(),
        room: home(name),
    }
}

#[tokio::test]
async fn a_late_window_gets_the_last_name_of_each_place_before_the_lines() {
    let (channel, address, _inbox) = start().await;
    channel.show_earlier(
        None,
        &[ToWindow::Traffic {
            channel: String::from("discord"),
            place: String::from("30/40"),
            who: String::from("Sora"),
            text: String::from("hi"),
            at: 1,
            files: Vec::new(),
            came: None,
            before_card: false,
        }],
    );
    let mut live = Window::open(&address).await;
    assert!(matches!(live.next().await, Some(ToWindow::Traffic { .. })));

    channel.named(
        String::from("discord"),
        String::from("30/40"),
        Some(RoomName::Direct),
    );
    channel.named(
        String::from("discord"),
        String::from("30/40"),
        home("#general"),
    );

    assert_eq!(
        live.next().await,
        Some(ToWindow::Named {
            channel: String::from("discord"),
            place: String::from("30/40"),
            room: Some(RoomName::Direct),
        })
    );
    assert_eq!(live.next().await, Some(general("30/40", "#general")));
    let mut late = Window::open(&address).await;
    assert_eq!(late.next().await, Some(general("30/40", "#general")));
    assert!(matches!(late.next().await, Some(ToWindow::Traffic { .. })));
    assert_eq!(
        channel.shown_places(),
        HashSet::from([(String::from("discord"), String::from("30/40"))])
    );
}

#[tokio::test]
async fn a_name_from_another_pc_is_passed_over() {
    let (channel, address, _inbox) = start().await;
    follow_main(&channel);
    let line = serde_json::to_string(&general("30/40", "#general")).expect("json");
    channel.show_line(None, &line, "main", "r1", 1);
    channel.show_line(None, r#"{"kind":"retried"}"#, "main", "r1", 2);
    let mut window = Window::open(&address).await;

    assert_eq!(window.next_raw().await, Some(ToWindow::Retried));
}

#[tokio::test]
async fn names_of_places_no_longer_shown_are_let_go() {
    let (channel, address, _inbox) = start().await;
    for n in 0..=BACKLOG {
        channel.named(String::from("discord"), n.to_string(), None);
    }
    channel.show_earlier(
        None,
        &[ToWindow::Traffic {
            channel: String::from("discord"),
            place: String::from("kept"),
            who: String::from("Sora"),
            text: String::from("hi"),
            at: 1,
            files: Vec::new(),
            came: None,
            before_card: false,
        }],
    );
    channel.named(String::from("discord"), String::from("kept"), None);
    let mut window = Window::open(&address).await;

    assert_eq!(
        window.next().await,
        Some(ToWindow::Named {
            channel: String::from("discord"),
            place: String::from("kept"),
            room: None,
        })
    );
    assert!(matches!(
        window.next().await,
        Some(ToWindow::Traffic { .. })
    ));
}

fn said(text: &str) -> String {
    serde_json::to_string(&ToWindow::Reply {
        text: text.to_owned(),
        files: Vec::new(),
        at: 1,
        before_card: false,
    })
    .expect("json")
}

fn reply(text: &str) -> Option<ToWindow> {
    Some(ToWindow::Reply {
        text: text.to_owned(),
        files: Vec::new(),
        at: 1,
        before_card: false,
    })
}

fn follow_main(channel: &AppChannel) {
    channel.take_backlog("main", backlog("r1", &[], 0));
}

fn backlog(run: &str, lines: &[&str], seq: u64) -> Backlog {
    Backlog {
        run: run.to_owned(),
        lines: lines.iter().map(|line| said(line)).collect(),
        seq,
        topic: None,
    }
}

#[tokio::test]
async fn a_backlog_from_another_pc_replaces_what_an_open_window_shows() {
    let (channel, address, _inbox) = start().await;
    channel
        .deliver(
            Place::new(MAIN),
            Content::parse("only here").expect("words"),
        )
        .await
        .expect("delivered");
    let mut window = Window::open(&address).await;
    assert_eq!(
        window.next().await.map(untimed),
        Some(ToWindow::Reply {
            text: String::from("only here"),
            files: Vec::new(),
            at: 0,
            before_card: false,
        })
    );

    channel.take_backlog(
        "main",
        backlog("r1", &["hello", "what should I call you?"], 2),
    );

    assert_eq!(window.next().await, Some(ToWindow::Again));
    assert_eq!(window.next().await, reply("hello"));
    assert_eq!(window.next().await, reply("what should I call you?"));
    assert_eq!(
        channel.backlog(None).lines,
        [said("hello"), said("what should I call you?")]
    );
}

#[tokio::test]
async fn only_later_lines_of_the_run_whose_backlog_was_taken_are_shown() {
    let (channel, address, _inbox) = start().await;
    channel.take_backlog("main", backlog("r1", &["hello"], 5));

    let followed = [
        channel.show_line(None, &said("hello"), "main", "r1", 5),
        channel.show_line(None, &said("nice to meet you"), "main", "r1", 6),
        channel.show_line(None, &said("nice to meet you"), "main", "r1", 6),
    ];
    let mut window = Window::open(&address).await;

    assert_eq!(
        followed,
        [Followed::Passed, Followed::Shown, Followed::Passed]
    );
    assert_eq!(window.next().await, reply("hello"));
    assert_eq!(window.next().await, reply("nice to meet you"));
}

#[tokio::test]
async fn a_line_from_a_restarted_or_another_pc_asks_for_its_backlog_once() {
    let (channel, _address, _inbox) = start().await;
    channel.take_backlog("main", backlog("r1", &["hello"], 500));

    let restarted = [
        channel.show_line(None, &said("after a restart"), "main", "r2", 1),
        channel.show_line(None, &said("and more"), "main", "r2", 2),
    ];
    channel.ask_failed(None);
    let again = channel.show_line(None, &said("and more"), "main", "r2", 3);
    channel.take_backlog(
        "main",
        backlog("r2", &["after a restart", "and more", "x"], 3),
    );
    let moved = channel.show_line(None, &said("from the next PC"), "next", "r9", 1);
    let never_taken = {
        let (fresh, _, _) = start().await;
        fresh.show_line(None, &said("hello"), "main", "r1", 1)
    };

    assert_eq!(restarted, [Followed::Behind, Followed::Passed]);
    assert_eq!(again, Followed::Behind);
    assert_eq!(moved, Followed::Behind);
    assert_eq!(never_taken, Followed::Behind);
    assert_eq!(channel.backlog(None).lines.len(), 3);
}

#[tokio::test]
async fn a_backlog_numbers_its_last_line() {
    let (channel, _address, _inbox) = start().await;
    let mut published = channel.published();
    channel
        .deliver(Place::new(MAIN), Content::parse("one").expect("words"))
        .await
        .expect("delivered");
    channel
        .deliver(Place::new(MAIN), Content::parse("two").expect("words"))
        .await
        .expect("delivered");

    let first = published.recv().await.expect("published");
    let second = published.recv().await.expect("published");

    assert_eq!((first.seq, second.seq), (1, 2));
    assert_eq!(channel.backlog(None).seq, 2);
}

#[tokio::test]
async fn lines_shown_while_answering_go_to_the_pc_that_answers_next() {
    let (here, _, _) = start().await;
    let (there, address, _inbox) = start().await;
    there
        .deliver(Place::new(MAIN), Content::parse("there").expect("words"))
        .await
        .expect("delivered");
    here.deliver(
        Place::new(MAIN),
        Content::parse("not answering").expect("words"),
    )
    .await
    .expect("delivered");
    here.answering(true);
    here.deliver(Place::new(MAIN), Content::parse("here").expect("words"))
        .await
        .expect("delivered");
    here.answering(false);
    let mut window = Window::open(&address).await;
    window.next().await;

    assert!(there.add_lines(None, here.own_lines(None)));
    assert!(
        !there.add_lines(None, here.own_lines(None)),
        "a line is added once"
    );
    here.take_backlog("there", there.backlog(None));

    assert_eq!(window.next().await, Some(ToWindow::Again));
    let texts: Vec<String> = here
        .backlog(None)
        .lines
        .iter()
        .filter_map(|line| match serde_json::from_str(line) {
            Ok(ToWindow::Reply { text, .. }) => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["there", "here"]);
    assert!(here.own_lines(None).is_empty());
}

fn owner_said(channel: &AppChannel) -> Vec<String> {
    channel
        .backlog(None)
        .lines
        .iter()
        .filter_map(|line| match serde_json::from_str(line) {
            Ok(ToWindow::Owner { text, .. }) => Some(text),
            _ => None,
        })
        .collect()
}

fn said_as(channel: &AppChannel, id: &str, text: &str) -> Incoming {
    channel.incoming(
        Some(id.to_owned()),
        Content::parse(text).expect("words"),
        None,
        None,
        None,
    )
}

#[tokio::test]
async fn words_said_here_while_no_pc_answers_show_once_on_the_pc_that_answers_next() {
    let (here, _, _) = start().await;
    let (there, _, _inbox) = start().await;
    here.show_said(&said_as(&here, "m1", "between"), String::from("here"));
    time::sleep(Duration::from_millis(5)).await;

    assert!(there.add_lines(None, here.own_lines(None)));
    there.show_said(&said_as(&there, "m1", "between"), String::from("here"));
    assert!(!there.add_lines(None, here.own_lines(None)));
    assert_eq!(owner_said(&there), ["between"]);

    here.answerer_shows(&there.said_here());
    here.take_backlog("there", there.backlog(None));
    assert_eq!(owner_said(&here), ["between"]);
    assert!(here.own_lines(None).is_empty());
}

#[tokio::test]
async fn words_the_pc_that_answers_already_shows_are_not_added_under_another_time() {
    let (here, _, _) = start().await;
    let (there, _, _inbox) = start().await;
    there.show_said(&said_as(&there, "m1", "twice"), String::from("here"));
    time::sleep(Duration::from_millis(5)).await;
    here.show_said(&said_as(&here, "m1", "twice"), String::from("here"));

    assert!(!there.add_lines(None, here.own_lines(None)));

    assert_eq!(owner_said(&there), ["twice"]);
}

#[tokio::test]
async fn words_another_pcs_backlog_left_out_show_again_once_this_pc_answers() {
    let (here, _, _) = start().await;
    let (there, _, _inbox) = start().await;
    here.show_said(&said_as(&here, "m1", "between"), String::from("here"));
    here.take_backlog("there", there.backlog(None));
    assert!(owner_said(&here).is_empty());

    here.answering(true);
    here.show_own_lines();

    assert_eq!(owner_said(&here), ["between"]);
}

#[tokio::test]
async fn a_window_splits_a_fact_without_saying_it_to_the_agent() {
    let (channel, address, mut inbox) = start().await;
    let mut splits = channel.splits();
    let mut window = Window::open(&address).await;
    let line = serde_json::to_string(&FromWindow::SplitFact {
        id: String::from("0194"),
    })
    .expect("json");
    send(&mut window.write, &line).await.expect("sent");

    let id = time::timeout(WAIT, splits.recv())
        .await
        .expect("in time")
        .expect("asked");
    assert_eq!(id, Split::Fact(String::from("0194")));
    assert!(
        time::timeout(Duration::from_millis(100), inbox.recv())
            .await
            .is_err()
    );
}

struct Home {
    channel: Arc<AppChannel>,
    address: Door,
    inbox: mpsc::UnboundedReceiver<Incoming>,
    pc: Arc<hub::Hub>,
    keep: Arc<hub::KeptInMemory>,
    identity: Identity,
}

async fn home_with_phones() -> Home {
    let (channel, address) = AppChannel::bind().expect("bound");
    let keep = Arc::new(hub::KeptInMemory::default());
    let identity = Identity::generate().expect("key");
    let (pc, _heard) = hub::Hub::start(hub::HubConfig {
        identity: identity.clone(),
        device: String::from("desk"),
        name: String::from("Desk"),
        address: None,
        listen: Some("127.0.0.1:0".parse().expect("address")),
        keep: Arc::clone(&keep) as Arc<dyn hub::Keep>,
    })
    .await
    .expect("started");
    channel.serve_windows(pc.windows().expect("windows"));
    let channel = Arc::new(channel);
    let (tx, inbox) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });
    Home {
        channel,
        address,
        inbox,
        pc,
        keep,
        identity,
    }
}

struct Phone {
    identity: Identity,
    hello: wire::Hello,
}

impl Phone {
    fn new() -> Self {
        Self {
            identity: Identity::generate().expect("key"),
            hello: wire::Hello {
                device: String::from("phone"),
                name: String::from("Phone"),
                address: None,
                window: false,
                generation: None,
            },
        }
    }

    async fn join(&self, home: &Home) -> away::Joined {
        let secret = home.keep.open_invite(now_secs() + 600).expect("invite");
        let code = Code {
            public_key: home.identity.public,
            secret,
            addresses: Vec::new(),
        };
        away::join(&self.identity, &self.hello, &code, &home.pc_address())
            .await
            .expect("joined")
    }

    async fn open(&self, home: &Home) -> Result<away::Window, String> {
        away::open(
            &self.identity,
            &self.hello,
            &home.identity.public,
            &[home.pc_address()],
        )
        .await
        .map_err(|refused| refused.to_string())
    }
}

impl Home {
    fn pc_address(&self) -> String {
        self.pc.listening().expect("listening").to_string()
    }
}

fn now_secs() -> u64 {
    u64::try_from(now_ms() / 1000).expect("after 1970")
}

async fn heard(phone: &away::Window) -> Option<ToWindow> {
    loop {
        match time::timeout(WAIT, phone.next()).await.expect("in time")? {
            ToWindow::Live { .. } | ToWindow::Working { .. } | ToWindow::Pcs { .. } => continue,
            line => return Some(untimed(line)),
        }
    }
}

async fn told_pcs(phone: &away::Window) -> KnownPcs {
    loop {
        let line = time::timeout(hub::BOOK_READ + WAIT, phone.next())
            .await
            .expect("in time");
        if let ToWindow::Pcs { known } = line.expect("open") {
            return known;
        }
    }
}

#[tokio::test]
async fn a_phone_that_joined_one_pc_is_told_of_the_others_and_opens_them() {
    let desk = home_with_phones().await;
    let laptop = home_with_phones().await;
    let phone = Phone::new();
    phone.join(&desk).await;
    let line = phone.open(&desk).await.expect("opened");
    let desk_key = hex(&desk.identity.public);
    let laptop_key = hex(&laptop.identity.public);

    let alone = told_pcs(&line).await;
    let approved = Peer {
        device: String::from("laptop"),
        name: String::from("Laptop"),
        public_key: laptop_key.clone(),
        address: Some(laptop.pc_address()),
        since: now_secs(),
        heard: now_secs(),
        window: false,
    };
    desk.keep
        .edit_book(&mut |book| book.approve(approved.clone()))
        .expect("kept");
    laptop
        .keep
        .edit_book(&mut |book| {
            book.approve(Peer {
                device: String::from("desk"),
                name: String::from("Desk"),
                public_key: desk_key.clone(),
                address: None,
                ..approved.clone()
            })
        })
        .expect("kept");
    let both = told_pcs(&line).await;
    time::timeout(WAIT * 4, async {
        while phone.open(&laptop).await.is_err() {
            time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the other PC hears of the phone and takes it");
    desk.keep
        .edit_book(&mut |book| book.remove(&laptop_key))
        .expect("kept");
    let after = told_pcs(&line).await;

    let named = |known: &KnownPcs| -> Vec<(String, Option<String>)> {
        known
            .pcs
            .iter()
            .map(|pc| (pc.public_key.clone(), pc.address.clone()))
            .collect()
    };
    assert_eq!(named(&alone), [(desk_key.clone(), None)]);
    assert_eq!(alone.pcs[0].name, "Desk");
    assert_eq!(
        named(&both),
        [
            (desk_key.clone(), None),
            (laptop_key.clone(), Some(laptop.pc_address())),
        ]
    );
    assert_eq!(named(&after), [(desk_key, None)]);
    assert_eq!(after.gone, [laptop_key]);
}

#[tokio::test]
async fn a_window_opens_at_the_address_that_leads_to_its_pc() {
    let desk = home_with_phones().await;
    let other = home_with_phones().await;
    let phone = Phone::new();
    phone.join(&desk).await;

    let line = away::open(
        &phone.identity,
        &phone.hello,
        &desk.identity.public,
        &[
            other.pc_address(),
            String::from("127.0.0.1:9"),
            desk.pc_address(),
        ],
    )
    .await
    .expect("opened");
    let nowhere = away::open(&phone.identity, &phone.hello, &desk.identity.public, &[]).await;

    assert_eq!(line.address(), desk.pc_address());
    assert!(nowhere.is_err());
}

#[tokio::test]
async fn a_phone_joins_with_a_code_and_talks_as_a_window_of_the_pc() {
    let mut home = home_with_phones().await;
    let phone = Phone::new();

    let joined = phone.join(&home).await;

    assert_eq!(joined.public_key, home.identity.public);
    assert_eq!(joined.hello.device, "desk");
    let book = home.keep.book().expect("book");
    let kept = book
        .find(&hex(&phone.identity.public))
        .expect("the phone is approved");
    assert!(kept.window);
    assert!(home.pc.approved().is_empty());
    home.channel
        .deliver(Place::new(MAIN), Content::parse("earlier").expect("words"))
        .await
        .expect("delivered");
    let window = phone.open(&home).await.expect("opened");
    assert_eq!(
        heard(&window).await,
        Some(ToWindow::Reply {
            files: Vec::new(),
            text: String::from("earlier"),
            at: 0,
            before_card: false,
        })
    );
    let mut desk = Window::open(&home.address).await;
    assert_eq!(
        desk.next_untimed().await,
        Some(ToWindow::Reply {
            files: Vec::new(),
            text: String::from("earlier"),
            at: 0,
            before_card: false,
        })
    );

    assert!(window.say(&FromWindow::Say {
        text: String::from("from the phone"),
        files: vec![String::from("/etc/hosts")],
        carried: Vec::new(),
        quote: None,
        id: None,
        topic: None,
    }));

    let incoming = time::timeout(WAIT, home.inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.content.as_str(), "from the phone");
    assert!(incoming.content.attachments().is_empty());
    crate::attachment::test_work();
    assert!(window.say(&FromWindow::Say {
        text: String::from("a photo"),
        files: Vec::new(),
        carried: vec![Carried {
            name: String::from("note.txt"),
            data: String::from("aGk="),
            id: String::from("7:note.txt"),
        }],
        quote: None,
        id: None,
        topic: None,
    }));
    let incoming = time::timeout(WAIT, home.inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    let attachments = incoming.content.attachments();
    assert_eq!(attachments.len(), 1);
    assert_eq!(std::fs::read(&attachments[0].path).expect("kept"), b"hi");
    let photo = ToWindow::Owner {
        quote: None,
        text: String::from("a photo"),
        files: vec![attachments[0].path.clone()],
        at: 0,
    };
    let echo = ToWindow::Owner {
        quote: None,
        text: String::from("from the phone"),
        files: Vec::new(),
        at: 0,
    };
    assert_eq!(heard(&window).await, Some(echo.clone()));
    assert_eq!(desk.next_untimed().await, Some(echo));
    let kept = ToWindow::Kept {
        files: vec![KeptFile {
            id: String::from("7:note.txt"),
            path: attachments[0].path.clone(),
        }],
    };
    let answered = [heard(&window).await, heard(&window).await];
    assert!(answered.contains(&Some(kept)), "{answered:?}");
    assert!(answered.contains(&Some(photo.clone())), "{answered:?}");
    assert_eq!(desk.next_untimed().await, Some(photo));
    assert!(home.pc.linked().is_empty());
    let key = hex(&phone.identity.public);
    let state = || home.keep.seen().peers.get(&key).map(|seen| seen.state);
    assert_eq!(state(), Some(hub::LinkState::Linked));
    drop(window);
    let dropped = time::timeout(WAIT, async {
        while state() != Some(hub::LinkState::Dropped) {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(dropped.is_ok(), "the phone still shows as linked");
}

#[tokio::test]
async fn a_phone_that_opens_again_ends_its_older_line_and_keeps_the_newer() {
    let home = home_with_phones().await;
    let phone = Phone::new();
    phone.join(&home).await;
    let older = phone.open(&home).await.expect("opened");
    assert_eq!(
        time::timeout(WAIT, older.next()).await.expect("in time"),
        Some(ToWindow::Working { busy: false })
    );

    let newer = phone.open(&home).await.expect("opened again");

    let ended = time::timeout(Duration::from_secs(15), async {
        while older.next().await.is_some() {}
    })
    .await;
    assert!(ended.is_ok(), "the older line was not ended");
    assert_eq!(
        time::timeout(WAIT, newer.next()).await.expect("in time"),
        Some(ToWindow::Working { busy: false })
    );
}

#[tokio::test]
async fn a_phone_that_never_joined_is_refused() {
    let home = home_with_phones().await;

    let opened = Phone::new().open(&home).await;

    assert!(opened.is_err());
}

#[tokio::test]
async fn a_phone_the_owner_takes_away_is_cut_off() {
    let home = home_with_phones().await;
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert_eq!(
        time::timeout(WAIT, window.next()).await.expect("in time"),
        Some(ToWindow::Working { busy: false })
    );

    home.keep
        .edit_book(&mut |book| book.remove(&hex(&phone.identity.public)))
        .expect("removed");

    let cut = time::timeout(Duration::from_secs(15), async {
        while window.next().await.is_some() {}
    })
    .await;
    assert!(cut.is_ok(), "the phone's line was not cut");
    assert!(phone.open(&home).await.is_err());
}

#[tokio::test]
async fn a_phone_that_links_as_a_pc_is_hung_up_on() {
    let home = home_with_phones().await;
    let phone = Phone::new();
    phone.join(&home).await;
    let stream = TcpStream::connect(home.pc_address())
        .await
        .expect("connected");

    let line = wire::dial(
        stream,
        &phone.identity,
        &home.identity.public,
        wire::Start::Link,
        &phone.hello,
    )
    .await
    .expect("handshake");
    let (_outbox, outgoing) = wire::outbox();
    let (heard, _hearing) = mpsc::unbounded_channel();

    let ended = time::timeout(WAIT, line.carry(outgoing, heard)).await;
    assert!(ended.is_ok(), "the line stayed up");
    assert!(home.pc.linked().is_empty());
}

async fn say_watched(window: &mut Window, watched: bool) {
    let line = serde_json::to_string(&FromWindow::Watched {
        watched,
        topic: None,
    })
    .expect("json");
    send(&mut window.write, &line).await.expect("sent");
}

async fn becomes(watched: &mut watch::Receiver<bool>, now: bool) {
    time::timeout(WAIT, watched.wait_for(|watched| *watched == now))
        .await
        .expect("in time")
        .expect("open");
}

#[tokio::test]
async fn the_owner_watches_while_any_window_says_it_shows_the_conversation() {
    let (channel, address, mut inbox) = start().await;
    let mut watched = channel.watched();
    assert!(!*watched.borrow());
    let mut first = Window::open(&address).await;
    let mut second = Window::open(&address).await;

    say_watched(&mut first, true).await;
    becomes(&mut watched, true).await;
    say_watched(&mut second, true).await;
    say_watched(&mut first, false).await;
    time::sleep(Duration::from_millis(100)).await;
    assert!(*watched.borrow(), "the other window still shows it");

    say_watched(&mut second, false).await;
    becomes(&mut watched, false).await;
    assert!(
        time::timeout(Duration::from_millis(100), inbox.recv())
            .await
            .is_err(),
        "watching is not the owner's words"
    );
}

#[tokio::test]
async fn a_window_that_hangs_up_is_no_longer_watched() {
    let (channel, address, _inbox) = start().await;
    let mut watched = channel.watched();
    let mut window = Window::open(&address).await;
    say_watched(&mut window, true).await;
    becomes(&mut watched, true).await;

    drop(window);

    becomes(&mut watched, false).await;
}

#[tokio::test]
async fn a_reveal_reaches_open_windows_and_is_not_kept_in_the_conversation() {
    let (channel, address, _inbox) = start().await;
    let mut window = Window::open(&address).await;
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(
        window.next_raw().await,
        Some(ToWindow::Live { .. })
    ));

    channel.reveal(Spot::Ask { id: 7 }, None);

    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Reveal {
            at: Spot::Ask { id: 7 },
            topic: None,
        })
    );
    assert!(channel.backlog(None).lines.is_empty());
}

#[tokio::test]
async fn a_window_that_connects_soon_after_a_reveal_hears_it_once_caught_up() {
    let (channel, address, _inbox) = start().await;
    channel
        .deliver(Place::new(MAIN), Content::parse("hi").expect("words"))
        .await
        .expect("delivered");
    channel.reveal(Spot::Form { id: 3 }, None);

    let mut window = Window::open(&address).await;

    assert_eq!(window.next_untimed().await, reply("hi").map(untimed));
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(
        window.next_raw().await,
        Some(ToWindow::Live { .. })
    ));
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Reveal {
            at: Spot::Form { id: 3 },
            topic: None,
        })
    );
}

#[tokio::test]
async fn a_reveal_nobody_heard_in_time_is_let_go() {
    let (mut channel, address) = AppChannel::bind().expect("bound");
    channel.reveal_for = Duration::ZERO;
    let channel = Arc::new(channel);
    let (tx, _rx) = mpsc::unbounded_channel();
    let running = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = running.run(Arc::new(Collect(tx))).await;
    });
    channel.reveal(Spot::End, None);

    let mut window = Window::open(&address).await;

    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(
        window.next_raw().await,
        Some(ToWindow::Live { .. })
    ));
    channel.reveal(Spot::Ask { id: 1 }, None);
    assert_eq!(
        window.next_raw().await,
        Some(ToWindow::Reveal {
            at: Spot::Ask { id: 1 },
            topic: None,
        })
    );
}

#[tokio::test]
async fn a_reveal_a_window_took_is_not_heard_by_the_next_window() {
    let (channel, address, _inbox) = start().await;
    channel.reveal(Spot::Form { id: 3 }, None);
    let mut first = Window::open(&address).await;
    assert_eq!(
        first.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(
        first.next_raw().await,
        Some(ToWindow::Live { .. })
    ));
    assert_eq!(
        first.next_raw().await,
        Some(ToWindow::Reveal {
            at: Spot::Form { id: 3 },
            topic: None,
        })
    );

    let mut second = Window::open(&address).await;

    assert_eq!(
        second.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(
        second.next_raw().await,
        Some(ToWindow::Live { .. })
    ));
    assert!(
        time::timeout(Duration::from_millis(200), second.lines.next_line())
            .await
            .is_err(),
        "a second window is not moved by a reveal that was taken"
    );
}

#[tokio::test]
async fn a_reveal_sent_to_an_open_window_is_not_held_for_one_that_connects_later() {
    let (channel, address, _inbox) = start().await;
    let mut open = Window::open(&address).await;
    assert_eq!(
        open.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(open.next_raw().await, Some(ToWindow::Live { .. })));
    channel.reveal(Spot::End, None);
    assert_eq!(
        open.next_raw().await,
        Some(ToWindow::Reveal {
            at: Spot::End,
            topic: None,
        })
    );
    drop(open);

    let mut later = Window::open(&address).await;

    assert_eq!(
        later.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(
        later.next_raw().await,
        Some(ToWindow::Live { .. })
    ));
    assert!(
        time::timeout(Duration::from_millis(200), later.lines.next_line())
            .await
            .is_err(),
        "a reveal an open window heard is not repeated to a window that connects later"
    );
}

#[tokio::test]
async fn a_reveal_never_goes_to_other_pcs_windows() {
    let (channel, _address, _inbox) = start().await;
    let line = serde_json::to_string(&ToWindow::Reveal {
        at: Spot::End,
        topic: None,
    })
    .expect("json");

    assert_eq!(
        channel.show_line(None, &line, "other", "r1", 1),
        Followed::Passed
    );
    assert!(channel.backlog(None).lines.is_empty());
}

#[tokio::test]
async fn a_reveal_waits_for_a_window_here_while_only_a_phone_is_open() {
    let home = home_with_phones().await;
    let phone = Phone::new();
    phone.join(&home).await;
    let away = phone.open(&home).await.expect("opened");
    assert_eq!(
        time::timeout(WAIT, away.next()).await.expect("in time"),
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(
        time::timeout(WAIT, away.next()).await.expect("in time"),
        Some(ToWindow::Live { .. })
    ));

    home.channel.reveal(Spot::Ask { id: 4 }, None);
    let mut desk = Window::open(&home.address).await;

    assert_eq!(
        desk.next_raw().await,
        Some(ToWindow::Working { busy: false })
    );
    assert!(matches!(desk.next_raw().await, Some(ToWindow::Live { .. })));
    assert_eq!(
        desk.next_raw().await,
        Some(ToWindow::Reveal {
            at: Spot::Ask { id: 4 },
            topic: None,
        })
    );
    home.channel
        .deliver(Place::new(MAIN), Content::parse("after").expect("words"))
        .await
        .expect("delivered");
    assert_eq!(heard(&away).await, reply("after").map(untimed));
}

async fn screen_door() -> (dotori_link::door::Proven, ScreenDoor) {
    let (door, doorway) = door::open(Name::Screen).expect("opened");
    let proven = doorway.admit().expect("admitting");
    (proven, ScreenDoor::new(move || Some(door.clone())))
}

#[tokio::test]
async fn a_phone_watches_the_browser_screen_through_its_line() {
    let home = home_with_phones().await;
    let (mut proven, door) = screen_door().await;
    home.channel.screen_door(door);
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::WatchScreen));
    let stream = time::timeout(WAIT, proven.next())
        .await
        .expect("in time")
        .expect("accepted");
    let mut stream = BufReader::new(stream);
    let mut hello = String::new();
    stream.read_line(&mut hello).await.expect("hello");
    assert_eq!(hello.trim(), "{}");
    let state = r#"{"kind":"state","mode":"idle"}"#;
    stream
        .get_mut()
        .write_all(format!("{state}\n").as_bytes())
        .await
        .expect("written");
    assert_eq!(
        heard(&window).await,
        Some(ToWindow::Screen {
            line: String::from(state)
        })
    );
    assert!(window.say(&FromWindow::ToScreen {
        line: String::from(r#"{"kind":"ask","id":1,"later":true}"#)
    }));
    let mut answer = String::new();
    time::timeout(WAIT, stream.read_line(&mut answer))
        .await
        .expect("in time")
        .expect("read");
    assert_eq!(answer.trim(), r#"{"kind":"ask","id":1,"later":true}"#);
}

#[tokio::test]
async fn a_window_on_this_pc_does_not_watch_the_screen_through_dotori() {
    let (channel, address, _inbox) = start().await;
    let (mut proven, door) = screen_door().await;
    channel.screen_door(door);
    let mut window = Window::open(&address).await;
    let line = serde_json::to_string(&FromWindow::WatchScreen).expect("json");
    send(&mut window.write, &line).await.expect("sent");
    assert!(
        time::timeout(Duration::from_millis(300), proven.next())
            .await
            .is_err()
    );
}

const BREAKS: &str = "breaks";

struct Shelf {
    glance: Glance,
    routines: std::sync::Mutex<RoutineList>,
    settled: AtomicBool,
    looks: AtomicU32,
    icons_read: AtomicBool,
    icons_unread: AtomicBool,
    login_turn: AtomicU64,
}

impl Keeping for Shelf {
    fn glance(&self) -> Glance {
        self.glance.clone()
    }

    fn find(&self, query: &str, before: Option<&str>, wanted: &AtomicBool) -> Finds {
        if query == "slow" {
            while wanted.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Finds {
            hits: vec![Hit {
                id: String::from("r1"),
                nth: 0,
                who: String::from("Me"),
                text: format!("{query} before {before:?}"),
                marks: vec![Mark { from: 0, to: 1 }],
                day: None,
                topic: None,
                channel: None,
            }],
            ..Finds::default()
        }
    }

    fn past(&self, id: &str, toward: Toward) -> PastRun {
        PastRun {
            lines: vec![PastLine {
                id: id.to_owned(),
                nth: 0,
                line: ToWindow::Again,
            }],
            older: (toward == Toward::Around).then(|| String::from("r0")),
            ..PastRun::default()
        }
    }

    fn routines(&self) -> RoutineList {
        locked(&self.routines).clone()
    }

    fn turn_routine(&self, id: &str, on: bool) -> RoutineList {
        let mut list = locked(&self.routines);
        for row in list.routines.iter_mut().filter(|row| row.id == id) {
            row.on = on;
        }
        list.clone()
    }

    fn remove_routine(&self, id: &str) -> RoutineList {
        let mut list = locked(&self.routines);
        list.routines.retain(|row| row.id != id);
        list.clone()
    }

    fn skills(&self) -> SkillList {
        SkillList {
            skills: vec![SkillRow {
                name: String::from("receipts"),
                summary: String::from("Files receipts."),
                files: 1,
                site: None,
            }],
            ..SkillList::default()
        }
    }

    fn skill_icons(&self) -> Vec<SiteIcon> {
        let read = self.icons_read.load(Ordering::SeqCst);
        vec![SiteIcon {
            site: String::from("shop.example.com"),
            picture: read.then(|| String::from("cGljdHVyZQ==")),
            reading: !read,
        }]
    }

    fn read_skill_icons(&self) {
        if !self.icons_unread.load(Ordering::SeqCst) {
            self.icons_read.store(true, Ordering::SeqCst);
        }
    }

    fn skill(&self, name: &str) -> Option<SkillPage> {
        (name == "receipts").then(|| SkillPage {
            name: String::from("receipts"),
            description: String::from("Files receipts."),
            site: None,
            body: String::from("# Steps"),
            base: String::from("seen"),
            confirmed: true,
            files: Vec::new(),
        })
    }

    fn remove_skill(&self, _: &str, base: &str) -> SkillList {
        if base == "seen" {
            SkillList::default()
        } else {
            SkillList {
                failed: Some(String::from("changed")),
                ..self.skills()
            }
        }
    }

    fn change_skill(&self, _: &str, base: &str, _: &str) -> Result<(), String> {
        if base == "seen" {
            Ok(())
        } else {
            Err(String::from("changed"))
        }
    }

    fn memory(&self, query: &str) -> MemoryList {
        let facts = vec![FactRow {
            id: String::from("f1"),
            text: String::from("Mina likes tea"),
            learned: String::from("2026-12-01"),
            subject: String::new(),
        }];
        MemoryList {
            query: query.to_owned(),
            overview: String::from("Keeps 1 memory from 2 records."),
            facts: facts
                .into_iter()
                .filter(|fact| fact.text.contains(query))
                .collect(),
            ..MemoryList::default()
        }
    }

    fn fact(&self, id: &str) -> Option<FactPage> {
        (id == "f1").then(|| FactPage {
            id: String::from("f1"),
            text: String::from("Mina likes tea"),
            learned: String::from("2026-12-01"),
            heard: Vec::new(),
            around: Vec::new(),
        })
    }

    fn usage(&self, span: UsageSpan) -> UsageReport {
        UsageReport {
            span,
            empty: Some(String::from("No tokens used yet.")),
            ..UsageReport::default()
        }
    }

    fn settings(&self, part: SettingsPart) -> SettingsPage {
        SettingsPage {
            part,
            title: String::from(if self.settled.load(Ordering::Relaxed) {
                "Settled"
            } else {
                "General"
            }),
            ..SettingsPage::default()
        }
    }

    fn settle(&self, part: SettingsPart) -> bool {
        if part == SettingsPart::Model {
            self.looks.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(5));
            return true;
        }
        part == SettingsPart::About && !self.settled.swap(true, Ordering::Relaxed)
    }

    fn set_setting(
        &self,
        part: SettingsPart,
        row: &str,
        value: &str,
        _: Option<&str>,
    ) -> SettingsPage {
        assert_ne!(row, BREAKS);
        SettingsPage {
            part,
            title: String::from("General"),
            about: String::new(),
            rows: vec![SettingsRow {
                id: row.to_owned(),
                label: String::from("Name"),
                under: None,
                group: String::new(),
                group_about: String::new(),
                hint: Vec::new(),
                status: None,
                value: SettingsValue::Text {
                    text: value.to_owned(),
                    longest: 20,
                    lines: false,
                    blank: String::new(),
                    digits: false,
                },
            }],
            empty: String::new(),
            note: None,
            late: false,
        }
    }

    fn vault(&self) -> dotori_link::window::VaultList {
        dotori_link::window::VaultList {
            about: String::from("Encrypted"),
            items: vec![dotori_link::window::VaultItem::Site {
                id: String::from("site:https://shop.example.com#1"),
                site: String::from("Shop"),
                host: String::from("shop.example.com"),
                username: Some(String::from("alice")),
                account: String::from("alice"),
                detail: String::from("Asks"),
                trusted: false,
                can_trust: true,
            }],
            empty: String::from("Empty"),
            no_match: String::from("No matches"),
            note: None,
        }
    }

    fn vault_icons(&self) -> Vec<SiteIcon> {
        self.skill_icons()
    }

    fn read_vault_icons(&self) {
        self.read_skill_icons();
    }

    fn change_secret(
        &self,
        _: &str,
        _: &[String],
        _: Option<&str>,
        _: &dotori_secret::Secret<String>,
    ) -> dotori_link::window::VaultList {
        self.vault()
    }

    fn forget_secret(&self, name: &str) -> dotori_link::window::VaultList {
        assert_ne!(name, BREAKS);
        self.vault()
    }

    fn change_site(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &dotori_secret::Secret<String>,
        _: bool,
    ) -> dotori_link::window::VaultList {
        self.vault()
    }

    fn unlink_site(&self, _: &str) -> dotori_link::window::VaultList {
        dotori_link::window::VaultList::default()
    }

    fn connectors(&self) -> dotori_link::window::ConnectorList {
        dotori_link::window::ConnectorList {
            items: vec![
                dotori_link::window::ConnectorItem::Mcp {
                    id: String::from("mcp:github"),
                    name: String::from("github"),
                    location: String::from("https://api.githubcopilot.com/mcp/"),
                    by_program: false,
                    address: String::from("https://api.githubcopilot.com/mcp/"),
                    program: String::new(),
                    args: String::new(),
                    multi_part: false,
                    has_token: true,
                    asks_token: true,
                    token_page: Some(String::from("https://github.com/settings/tokens")),
                    client_id: String::new(),
                    has_client_secret: false,
                    has_login: false,
                    ask: String::from("auto"),
                    ask_label: String::from("Automatic"),
                    icon: Some(String::from("connector:github")),
                    status: None,
                },
                dotori_link::window::ConnectorItem::Script {
                    id: String::from("script:gmail"),
                    name: String::from("gmail"),
                    description: String::from("Gmail IMAP"),
                    hosts: String::from("imap.gmail.com"),
                    ask: String::from("auto"),
                    ask_label: String::from("Automatic"),
                    status: None,
                },
            ],
            empty: String::from("No connectors yet."),
            no_match: String::from("No matches"),
            ..dotori_link::window::ConnectorList::default()
        }
    }

    fn connector_icons(&self) -> Vec<SiteIcon> {
        let read = self.icons_read.load(Ordering::SeqCst);
        vec![SiteIcon {
            site: String::from("connector:github"),
            picture: read.then(|| String::from("cGljdHVyZQ==")),
            reading: !read,
        }]
    }

    fn read_connector_icons(&self) {
        self.read_skill_icons();
    }

    fn add_connector(&self, input: &AddConnector) -> dotori_link::window::ConnectorList {
        let mut list = self.connectors();
        list.items.push(dotori_link::window::ConnectorItem::Mcp {
            id: format!("mcp:{}", input.name),
            name: input.name.clone(),
            location: input.address.clone(),
            by_program: input.by_program,
            address: input.address.clone(),
            program: input.program.clone(),
            args: input.args.clone(),
            multi_part: false,
            has_token: !input.token.expose().is_empty(),
            asks_token: true,
            token_page: None,
            client_id: String::new(),
            has_client_secret: false,
            has_login: false,
            ask: input.ask.clone(),
            ask_label: input.ask.clone(),
            icon: None,
            status: None,
        });
        list
    }

    fn change_connector(&self, input: &ChangeConnector) -> dotori_link::window::ConnectorList {
        let mut list = self.connectors();
        for item in &mut list.items {
            if let dotori_link::window::ConnectorItem::Mcp { name, ask, .. } = item
                && name == &input.was
            {
                *name = input.name.clone();
                *ask = input.ask.clone();
            }
        }
        list
    }

    fn connector_login(
        &self,
        _step: dotori_link::window::LoginStep,
    ) -> dotori_link::window::ConnectorList {
        self.login_turn.store(1, Ordering::Relaxed);
        self.connectors()
    }

    fn connector_login_turn(&self, seen: Option<u64>) -> (u64, bool) {
        if seen == Some(1) {
            self.login_turn.store(2, Ordering::Relaxed);
        }
        let turn = self.login_turn.load(Ordering::Relaxed);
        (turn, turn == 1)
    }

    fn remove_connector(&self, name: &str) -> dotori_link::window::ConnectorList {
        assert_ne!(name, BREAKS);
        let mut list = self.connectors();
        list.items.retain(|item| match item {
            dotori_link::window::ConnectorItem::Mcp { name: kept, .. } => kept != name,
            _ => true,
        });
        list
    }

    fn set_script_connector_ask(
        &self,
        name: &str,
        ask: &str,
    ) -> dotori_link::window::ConnectorList {
        let mut list = self.connectors();
        for item in &mut list.items {
            if let dotori_link::window::ConnectorItem::Script {
                name: kept,
                ask: current,
                ..
            } = item
                && kept == name
            {
                *current = ask.to_owned();
            }
        }
        list
    }

    fn remove_script_connector(&self, name: &str) -> dotori_link::window::ConnectorList {
        let mut list = self.connectors();
        list.items.retain(|item| match item {
            dotori_link::window::ConnectorItem::Script { name: kept, .. } => kept != name,
            _ => true,
        });
        list
    }
}

fn shelf() -> Arc<Shelf> {
    Arc::new(Shelf {
        glance: Glance {
            coming: Vec::new(),
            learned: vec![Glimpse {
                id: String::from("f1"),
                title: String::from("Mina likes tea"),
                under: Some(String::from("Today")),
            }],
            changed: vec![Glimpse {
                id: String::from("receipts"),
                title: String::from("receipts"),
                under: None,
            }],
        },
        settled: AtomicBool::new(false),
        looks: AtomicU32::new(0),
        icons_read: AtomicBool::new(false),
        icons_unread: AtomicBool::new(false),
        login_turn: AtomicU64::new(0),
        routines: std::sync::Mutex::new(RoutineList {
            routines: vec![RoutineRow {
                id: String::from("brief"),
                name: String::from("Morning brief"),
                about: String::from("Sums up the day's schedule and weather"),
                under: String::from("Every day at 8:00"),
                next: Some(String::from("Tomorrow 8:00 AM")),
                on: true,
                failed: None,
                app: None,
            }],
            ..RoutineList::default()
        }),
    })
}

#[tokio::test]
async fn a_phone_asks_what_its_drawer_lists() {
    let home = home_with_phones().await;
    let shelf = shelf();
    home.channel.keeping(shelf.clone());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Glance));
    assert_eq!(
        heard(&window).await,
        Some(ToWindow::Glanced {
            glance: shelf.glance.clone()
        })
    );
}

#[tokio::test]
async fn a_phone_searches_what_was_said_and_a_new_search_ends_the_one_before() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Find {
        query: String::from("slow"),
        before: None,
    }));
    assert!(window.say(&FromWindow::Find {
        query: String::from("tea"),
        before: Some(String::from("r9")),
    }));
    let Some(ToWindow::Found {
        query,
        before,
        found,
    }) = heard(&window).await
    else {
        panic!("what was found");
    };
    assert_eq!((query.as_str(), before.as_deref()), ("tea", Some("r9")));
    assert_eq!(found.hits[0].text, "tea before Some(\"r9\")");

    assert!(window.say(&FromWindow::Past {
        id: String::from("r1"),
        toward: Toward::Around,
    }));
    let Some(ToWindow::PastShown { id, toward, run }) = heard(&window).await else {
        panic!("the conversation around it");
    };
    assert_eq!((id.as_str(), toward), ("r1", Toward::Around));
    assert_eq!(run.older.as_deref(), Some("r0"));
    assert_eq!(run.lines.len(), 1);
}

#[tokio::test]
async fn a_phone_turns_off_and_removes_a_routine_and_sees_the_page_after() {
    let home = home_with_phones().await;
    let shelf = shelf();
    home.channel.keeping(shelf.clone());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Routines));
    let Some(ToWindow::RoutinesListed { list }) = heard(&window).await else {
        panic!("the routines page");
    };
    assert!(list.routines[0].on);
    assert!(window.say(&FromWindow::TurnRoutine {
        id: String::from("brief"),
        on: false,
    }));
    let Some(ToWindow::RoutinesListed { list }) = heard(&window).await else {
        panic!("the page after turning it off");
    };
    assert!(!list.routines[0].on);
    assert!(window.say(&FromWindow::RemoveRoutine {
        id: String::from("brief"),
    }));
    let Some(ToWindow::RoutinesListed { list }) = heard(&window).await else {
        panic!("the page after removing it");
    };
    assert!(list.routines.is_empty());
}

#[tokio::test]
async fn a_phone_opens_a_skill_and_removes_it() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Skill {
        name: String::from("receipts"),
    }));
    let Some(ToWindow::SkillShown { name, skill, .. }) = heard(&window).await else {
        panic!("the skill");
    };
    assert_eq!(name, "receipts");
    let base = skill.expect("found").base;
    for (base, kept) in [("seen", true), ("older", false)] {
        assert!(window.say(&FromWindow::ChangeSkill {
            name: String::from("receipts"),
            base: String::from(base),
            body: String::from("# Steps\n\nOpen the orders."),
        }));
        let Some(ToWindow::SkillShown {
            changed, refused, ..
        }) = heard(&window).await
        else {
            panic!("the skill after the change");
        };
        assert_eq!(changed, kept);
        assert_eq!(refused.is_none(), kept);
    }
    assert!(window.say(&FromWindow::RemoveSkill {
        name: String::from("receipts"),
        base,
    }));
    let Some(ToWindow::SkillsListed { list }) = heard(&window).await else {
        panic!("the skills page");
    };
    assert!(list.skills.is_empty());
}

#[tokio::test]
async fn a_phone_gets_the_site_icons_before_the_skills_page_and_again_once_read() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Skills));
    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("the icons this PC keeps");
    };
    assert_eq!(
        icons,
        [SiteIcon {
            site: String::from("shop.example.com"),
            picture: None,
            reading: true,
        }]
    );
    let Some(ToWindow::SkillsListed { list }) = heard(&window).await else {
        panic!("the skills page");
    };
    assert_eq!(list.skills.len(), 1);
    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("the icons once read");
    };
    assert_eq!(
        icons,
        [SiteIcon {
            site: String::from("shop.example.com"),
            picture: Some(String::from("cGljdHVyZQ==")),
            reading: false,
        }]
    );
    assert!(window.say(&FromWindow::Skills));
    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("the kept icons");
    };
    assert!(icons.iter().all(|icon| !icon.reading));
    let Some(ToWindow::SkillsListed { .. }) = heard(&window).await else {
        panic!("the skills page again");
    };
    assert!(window.say(&FromWindow::Glance));
    let Some(ToWindow::Glanced { .. }) = heard(&window).await else {
        panic!("nothing more follows icons that were all kept");
    };
}

#[tokio::test]
async fn a_site_this_pc_could_not_ask_is_no_longer_being_read_once_it_tried() {
    let home = home_with_phones().await;
    let shelf = shelf();
    shelf.icons_unread.store(true, Ordering::SeqCst);
    home.channel.keeping(shelf);
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Skills));
    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("the icons this PC keeps");
    };
    assert!(icons.iter().all(|icon| icon.reading));
    let Some(ToWindow::SkillsListed { .. }) = heard(&window).await else {
        panic!("the skills page");
    };
    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("the icons once tried");
    };
    assert_eq!(
        icons,
        [SiteIcon {
            site: String::from("shop.example.com"),
            picture: None,
            reading: false,
        }]
    );
}

#[tokio::test]
async fn a_phone_finds_a_fact_and_opens_it() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Memory {
        query: String::from("coffee"),
    }));
    let Some(ToWindow::MemoryListed { list }) = heard(&window).await else {
        panic!("the memory page");
    };
    assert_eq!(list.query, "coffee");
    assert!(list.facts.is_empty());
    assert!(window.say(&FromWindow::Fact {
        id: String::from("f1"),
    }));
    let Some(ToWindow::FactShown { id, fact }) = heard(&window).await else {
        panic!("the fact");
    };
    assert_eq!(id, "f1");
    assert_eq!(fact.expect("found").text, "Mina likes tea");
}

#[tokio::test]
async fn a_phone_asks_for_the_usage_of_a_span() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Usage {
        span: UsageSpan::Week,
    }));
    let Some(ToWindow::UsageShown { usage }) = heard(&window).await else {
        panic!("the usage page");
    };
    assert_eq!(usage.span, UsageSpan::Week);
}

#[tokio::test]
async fn a_phone_opens_a_settings_part_and_hears_it_again_after_a_change() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");

    assert!(window.say(&FromWindow::SetSetting {
        part: SettingsPart::General,
        row: String::from("assistant"),
        value: String::from("밤톨"),
        was: None,
    }));
    let Some(ToWindow::SettingsShown { page }) = heard(&window).await else {
        panic!("the settings part");
    };

    assert_eq!(page.part, SettingsPart::General);
    assert_eq!(page.rows[0].id, "assistant");
}

#[tokio::test]
async fn a_phone_hears_which_ask_this_pc_failed_to_answer_and_the_next_one_is_answered() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    let part = SettingsPart::General;

    assert!(window.say(&FromWindow::SetSetting {
        part,
        row: String::from(BREAKS),
        value: String::new(),
        was: None,
    }));
    assert_eq!(
        heard(&window).await,
        Some(ToWindow::Unanswered {
            page: AskedPage::Settings { part }
        })
    );
    assert!(window.say(&FromWindow::Settings { part }));
    assert!(matches!(
        heard(&window).await,
        Some(ToWindow::SettingsShown { .. })
    ));

    assert!(window.say(&FromWindow::ForgetSecret {
        name: String::from(BREAKS),
    }));
    assert_eq!(
        heard(&window).await,
        Some(ToWindow::Unanswered {
            page: AskedPage::Vault
        })
    );
    assert!(window.say(&FromWindow::RemoveConnector {
        name: String::from(BREAKS),
    }));
    assert_eq!(
        heard(&window).await,
        Some(ToWindow::Unanswered {
            page: AskedPage::Connectors
        })
    );
}

#[tokio::test]
async fn a_phone_hears_a_settings_part_at_once_and_again_when_a_slow_answer_changes_it() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");

    assert!(window.say(&FromWindow::Settings {
        part: SettingsPart::About,
    }));

    for title in ["General", "Settled"] {
        let Some(ToWindow::SettingsShown { page }) = heard(&window).await else {
            panic!("the settings part");
        };
        assert_eq!(
            (page.part, page.title.as_str(), page.late),
            (SettingsPart::About, title, title == "Settled")
        );
    }
}

#[tokio::test]
async fn looking_for_an_open_settings_part_stops_when_the_phone_goes() {
    let home = home_with_phones().await;
    let shelf = shelf();
    home.channel.keeping(shelf.clone());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::Settings {
        part: SettingsPart::Model,
    }));
    let looks = || shelf.looks.load(Ordering::Relaxed);
    time::timeout(WAIT, async {
        while looks() < 2 {
            time::sleep(Duration::from_millis(5)).await;
        }
        drop(window);
        let mut before = 0;
        while before != looks() {
            before = looks();
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the looking stopped");
}

#[tokio::test]
async fn a_phone_says_how_it_hears_notices_and_hears_them_until_it_goes() {
    let home = home_with_phones().await;
    let mut seats = home.channel.seats();
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    let seat = Seat {
        address: Secret::from("ExponentPushToken[phone]"),
        seal: seal::new_seal().expect("seal"),
        pusher: Pusher::Google,
    };
    assert!(window.say(&FromWindow::Notices {
        stays: true,
        push: Some(seat.clone()),
    }));
    let seated = time::timeout(WAIT, seats.recv())
        .await
        .expect("in time")
        .expect("seated");
    let id = hex(&phone.identity.public);
    assert_eq!(
        seated,
        Seated {
            phone: id.clone(),
            push: Some(seat),
        }
    );
    assert_eq!(*home.channel.staying().borrow(), HashSet::from([id]));
    let preview = Preview {
        tag: String::from("reply"),
        title: String::from("dotori"),
        body: String::from("Done"),
    };
    home.channel.tell_phones(&ToWindow::Notice {
        preview: preview.clone(),
    });
    assert_eq!(heard(&window).await, Some(ToWindow::Notice { preview }));
    drop(window);
    time::timeout(WAIT, async {
        while !home.channel.staying().borrow().is_empty() {
            time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the phone leaves");
}

#[tokio::test]
async fn a_window_on_this_pc_never_counts_as_a_phone() {
    let mut home = home_with_phones().await;
    let mut seats = home.channel.seats();
    let mut window = Window::open(&home.address).await;
    let line = serde_json::to_string(&FromWindow::Notices {
        stays: true,
        push: None,
    })
    .expect("json");
    send(&mut window.write, &line).await.expect("sent");
    window.say("after").await;

    time::timeout(WAIT, home.inbox.recv())
        .await
        .expect("in time")
        .expect("heard");
    assert!(seats.try_recv().is_err());
    assert!(home.channel.staying().borrow().is_empty());
}

fn only_bob(event: ToWindow) -> Option<ToWindow> {
    match event {
        ToWindow::Traffic { who, .. } if who != "Bob" => None,
        event => Some(event),
    }
}

fn traffic_from(who: &str) -> Traffic {
    Traffic {
        address: Address {
            channel: ChannelId::parse("slack").expect("valid"),
            place: Place::new("C1"),
        },
        who: who.to_owned(),
        text: String::from("ping"),
        topic: None,
        files: Vec::new(),
        before_card: false,
    }
}

#[tokio::test]
async fn every_window_line_earlier_or_live_is_shaped_before_any_window_sees_it() {
    let (channel, address, _inbox) = start().await;
    channel.shape(only_bob);
    let mut published = channel.published();
    channel.show_earlier(
        None,
        &[
            ToWindow::Traffic {
                channel: String::from("slack"),
                place: String::from("C1"),
                who: String::from("Alice"),
                text: String::from("before"),
                at: 1,
                files: Vec::new(),
                came: None,
                before_card: false,
            },
            ToWindow::Reply {
                files: Vec::new(),
                text: String::from("kept"),
                at: 2,
                before_card: false,
            },
        ],
    );
    channel.show(traffic_from("Alice")).await.expect("shown");
    channel.show(traffic_from("Bob")).await.expect("shown");
    let mut window = Window::open(&address).await;

    assert_eq!(
        window.next().await,
        Some(ToWindow::Reply {
            files: Vec::new(),
            text: String::from("kept"),
            at: 2,
            before_card: false,
        })
    );
    assert!(matches!(
        window.next_untimed().await,
        Some(ToWindow::Traffic { who, .. }) if who == "Bob"
    ));
    let live = published.recv().await.expect("published");
    assert!(live.line.contains("Bob"));
}

fn job(id: &str, started: i64, count: u32, ended: bool) -> dotori_link::window::JobNow {
    dotori_link::window::JobNow {
        id: id.to_owned(),
        started,
        steps: Vec::new(),
        count,
        ended: ended.then_some(dotori_link::window::JobEnd {
            at: started + 1,
            finished: true,
            stopped: false,
            no_model: false,
            limit: None,
        }),
        ran: None,
        ..Default::default()
    }
}

#[test]
fn job_news_only_moves_forward() {
    let (channel, _address) = AppChannel::bind().expect("bound");
    channel.job_now(job("a", 1, 2, false));
    channel.job_now(job("a", 1, 1, false));
    assert_eq!(channel.jobs_now(), vec![job("a", 1, 2, false)]);
    channel.job_now(job("a", 1, 0, true));
    channel.job_now(job("a", 1, 3, false));
    assert_eq!(channel.jobs_now(), vec![job("a", 1, 0, true)]);
}

#[test]
fn jobs_that_never_end_are_still_let_go_once_too_many_are_known() {
    let (channel, _address) = AppChannel::bind().expect("bound");
    for started in 0..40 {
        channel.job_now(job(&format!("job-{started}"), started, 0, false));
    }
    let known = channel.jobs_now();
    assert_eq!(known.len(), 32);
    assert!(!known.iter().any(|now| now.id == "job-0"));
    assert!(known.iter().any(|now| now.id == "job-39"));
}

async fn say_named(window: &mut Window, text: &str, id: &str) {
    let line = serde_json::to_string(&FromWindow::Say {
        quote: None,
        files: Vec::new(),
        carried: Vec::new(),
        text: text.to_owned(),
        id: Some(id.to_owned()),
        topic: None,
    })
    .expect("json");
    send(&mut window.write, &line).await.expect("sent");
}

#[tokio::test]
async fn a_message_a_window_sends_again_under_its_name_is_taken_once_and_answered_both_times() {
    let (_channel, address, mut inbox) = start().await;
    let mut first = Window::open(&address).await;
    let taken = Some(ToWindow::Taken {
        id: String::from("m1"),
    });
    let echo = Some(ToWindow::Owner {
        quote: None,
        text: String::from("on my way"),
        files: Vec::new(),
        at: 0,
    });

    say_named(&mut first, "on my way", "m1").await;

    let heard = [first.next_untimed().await, first.next_untimed().await];
    assert!(heard.contains(&taken) && heard.contains(&echo));
    let incoming = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.content.as_str(), "on my way");

    let mut again = Window::open(&address).await;
    assert_eq!(again.next_untimed().await, echo);
    say_named(&mut again, "on my way", "m1").await;
    assert_eq!(again.next_untimed().await, taken);
    say_named(&mut again, "and here", "m2").await;
    let incoming = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.content.as_str(), "and here");
}

#[tokio::test]
async fn a_message_under_a_name_too_long_to_keep_is_taken_as_one_with_no_name() {
    let (_channel, address, mut inbox) = start().await;
    let mut window = Window::open(&address).await;
    let long = "n".repeat(65);

    say_named(&mut window, "one", &long).await;
    say_named(&mut window, "two", &long).await;

    for text in ["one", "two"] {
        let incoming = time::timeout(WAIT, inbox.recv())
            .await
            .expect("in time")
            .expect("pushed");
        assert_eq!(incoming.content.as_str(), text);
        assert!(matches!(window.next().await, Some(ToWindow::Owner { .. })));
    }
}

#[tokio::test]
async fn a_message_another_pc_took_is_answered_and_not_taken_again() {
    let (channel, address, mut inbox) = start().await;
    let mut window = Window::open(&address).await;
    channel.shown_elsewhere(String::from("m1"));

    say_named(&mut window, "said to the other PC", "m1").await;
    assert_eq!(
        window.next_untimed().await,
        Some(ToWindow::Taken {
            id: String::from("m1"),
        })
    );
    say_named(&mut window, "said here", "m2").await;

    let incoming = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.content.as_str(), "said here");
    assert_eq!(incoming.id.as_str(), "m2");
}

#[tokio::test]
async fn words_name_this_pc_when_typed_on_it_and_no_pc_when_typed_on_a_phone() {
    let mut home = home_with_phones().await;
    home.channel.on_pc(String::from("Desk"));
    let phone = Phone::new();
    phone.join(&home).await;
    let away = phone.open(&home).await.expect("opened");
    let mut desk = Window::open(&home.address).await;

    desk.say("typed on the desk").await;
    let typed = time::timeout(WAIT, home.inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert!(away.say(&FromWindow::Say {
        text: String::from("typed on the phone"),
        files: Vec::new(),
        carried: Vec::new(),
        quote: None,
        id: None,
        topic: None,
    }));
    let away_typed = time::timeout(WAIT, home.inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");

    assert_eq!(typed.pc.as_deref(), Some("Desk"));
    assert_eq!(away_typed.pc, None);
}

#[tokio::test]
async fn topics_the_owner_placed_keep_their_order_when_one_speaks() {
    let (channel, address, _inbox) = start().await;
    let topic = |id: &str, created_ms: i64, place: Option<i64>| TopicMeta {
        id: String::from(id),
        name: String::from(id),
        created_ms,
        place,
        instructions: String::new(),
    };
    channel.set_topics(vec![topic("old", 100, None), topic("new", 200, None)]);
    let mut window = Window::open(&address).await;
    let mut shown = async || match window.next().await {
        Some(ToWindow::Topics { list, arranges, .. }) => {
            assert!(arranges);
            list.into_iter().map(|topic| topic.id).collect::<Vec<_>>()
        }
        other => panic!("expected the topics, got {other:?}"),
    };
    assert_eq!(shown().await, ["new", "old"]);

    channel.set_topics(vec![
        topic("made since", 50, None),
        topic("old", 100, Some(1)),
        topic("new", 200, Some(0)),
    ]);
    assert_eq!(shown().await, ["made since", "new", "old"]);

    channel
        .deliver(
            place_of_topic(Some("old")),
            Content::parse("끝냈어요").expect("words"),
        )
        .await
        .expect("delivered");
    assert_eq!(shown().await, ["made since", "new", "old"]);
}

#[tokio::test]
async fn windows_switch_topics_isolate_live_messages_and_track_unread_dots() {
    let (channel, address, mut inbox) = start().await;
    channel.set_topics(vec![TopicMeta {
        id: String::from("t1"),
        name: String::from("여행"),
        created_ms: 100,
        place: None,
        instructions: String::new(),
    }]);
    let mut window = Window::open(&address).await;
    say_watched(&mut window, true).await;
    let mut watched = channel.watched();
    becomes(&mut watched, true).await;

    let Some(ToWindow::Topics {
        list,
        default_unread,
        ..
    }) = window.next().await
    else {
        panic!("expected initial topics list");
    };
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "t1");
    assert!(!list[0].unread);
    assert!(!default_unread);

    channel
        .deliver(
            place_of_topic(Some("t1")),
            Content::parse("오사카 항공권 확인했어요").expect("words"),
        )
        .await
        .expect("delivered");

    let Some(ToWindow::Topics {
        list,
        default_unread,
        ..
    }) = window.next().await
    else {
        panic!("expected unread topic update");
    };
    assert!(list[0].unread);
    assert_eq!(list[0].preview.as_deref(), Some("오사카 항공권 확인했어요"));
    assert!(!default_unread);

    let open = serde_json::to_string(&FromWindow::OpenTopic {
        topic: Some(String::from("t1")),
    })
    .expect("json");
    send(&mut window.write, &open).await.expect("sent");

    assert_eq!(window.next().await, Some(ToWindow::Again));
    assert_eq!(
        window.next().await,
        Some(ToWindow::Topic {
            topic: Some(String::from("t1")),
        })
    );
    assert_eq!(
        window.next_untimed().await,
        Some(ToWindow::Reply {
            text: String::from("오사카 항공권 확인했어요"),
            files: Vec::new(),
            at: 0,
            before_card: false,
        })
    );
    let Some(ToWindow::Topics { list, .. }) = window.next().await else {
        panic!("expected topics after open");
    };
    assert!(!list[0].unread, "opening a watched topic clears unread");

    let say_t1 = serde_json::to_string(&FromWindow::Say {
        text: String::from("호텔도 찾아줘"),
        files: Vec::new(),
        carried: Vec::new(),
        quote: None,
        id: None,
        topic: Some(String::from("t1")),
    })
    .expect("json");
    send(&mut window.write, &say_t1).await.expect("sent");
    let incoming = time::timeout(WAIT, inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.topic.as_deref(), Some("t1"));
    assert_eq!(incoming.place.as_str(), "t1");
}

#[tokio::test]
async fn a_phone_hears_vault_icons_and_changes() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");

    assert!(window.say(&FromWindow::Vault));
    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("expected initial site icons before vault list");
    };
    assert_eq!(icons.len(), 1);
    assert!(icons[0].reading);

    let Some(ToWindow::VaultListed { list }) = heard(&window).await else {
        panic!("expected vault list");
    };
    assert_eq!(list.items.len(), 1);

    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("expected refreshed site icons");
    };
    assert!(!icons[0].reading);
    assert!(icons[0].picture.is_some());

    assert!(window.say(&FromWindow::UnlinkSite {
        name: String::from("site:https://shop.example.com#1"),
    }));
    let Some(ToWindow::VaultListed { list }) = heard(&window).await else {
        panic!("expected updated vault list after unlink");
    };
    assert!(list.items.is_empty());
}

#[tokio::test]
async fn a_window_hears_how_far_the_sign_in_to_a_connector_gets() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");
    assert!(window.say(&FromWindow::ConnectorLogin {
        step: dotori_link::window::LoginStep::Cancel,
    }));
    for late in [false, true, true] {
        let Some(ToWindow::ConnectorsListed { list }) = heard(&window).await else {
            panic!("expected the connectors list");
        };
        assert_eq!(list.late, late);
    }
}

#[tokio::test]
async fn a_phone_hears_connector_icons_and_changes() {
    let home = home_with_phones().await;
    home.channel.keeping(shelf());
    let phone = Phone::new();
    phone.join(&home).await;
    let window = phone.open(&home).await.expect("opened");

    assert!(window.say(&FromWindow::Connectors));
    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("expected initial site icons before connectors list");
    };
    assert_eq!(icons.len(), 1);
    assert_eq!(icons[0].site, "connector:github");
    assert!(icons[0].reading);

    let Some(ToWindow::ConnectorsListed { list }) = heard(&window).await else {
        panic!("expected connectors list");
    };
    assert_eq!(list.items.len(), 2);

    let Some(ToWindow::SiteIcons { icons }) = heard(&window).await else {
        panic!("expected refreshed connector icons");
    };
    assert_eq!(icons[0].site, "connector:github");
    assert!(!icons[0].reading);
    assert!(icons[0].picture.is_some());

    assert!(window.say(&FromWindow::AddConnector {
        preset: Some(String::from("context7")),
        name: String::from("context7"),
        by_program: false,
        address: String::from("https://mcp.context7.com/mcp"),
        program: String::new(),
        args: String::new(),
        token: Secret::new(String::from("tok-1")),
        ask: String::from("never"),
        client_id: String::new(),
        client_secret: Secret::default(),
        signs_in: false,
    }));
    let Some(ToWindow::ConnectorsListed { list }) = heard(&window).await else {
        panic!("expected connectors list after add");
    };
    assert_eq!(list.items.len(), 3);

    assert!(window.say(&FromWindow::ChangeConnector {
        was: String::from("github"),
        name: String::from("gh"),
        by_program: false,
        address: String::from("https://api.githubcopilot.com/mcp/"),
        program: String::new(),
        args: String::new(),
        token: Secret::new(String::new()),
        client_id: String::new(),
        client_secret: Secret::new(String::new()),
        ask: String::from("every"),
        signs_in: false,
    }));
    let Some(ToWindow::ConnectorsListed { list }) = heard(&window).await else {
        panic!("expected connectors list after change");
    };
    assert!(matches!(
        &list.items[0],
        dotori_link::window::ConnectorItem::Mcp { name, ask, .. }
            if name == "gh" && ask == "every"
    ));

    assert!(window.say(&FromWindow::RemoveConnector {
        name: String::from("github"),
    }));
    let Some(ToWindow::ConnectorsListed { list }) = heard(&window).await else {
        panic!("expected connectors list after remove");
    };
    assert_eq!(list.items.len(), 1);

    assert!(window.say(&FromWindow::SetScriptConnectorAsk {
        name: String::from("gmail"),
        ask: String::from("every"),
    }));
    let Some(ToWindow::ConnectorsListed { list }) = heard(&window).await else {
        panic!("expected connectors list after script ask update");
    };
    assert!(matches!(
        &list.items[1],
        dotori_link::window::ConnectorItem::Script { name, ask, .. }
            if name == "gmail" && ask == "every"
    ));

    assert!(window.say(&FromWindow::RemoveScriptConnector {
        name: String::from("gmail"),
    }));
    let Some(ToWindow::ConnectorsListed { list }) = heard(&window).await else {
        panic!("expected connectors list after script remove");
    };
    assert_eq!(list.items.len(), 1);
}

fn travel() -> TopicMeta {
    TopicMeta {
        id: String::from("t1"),
        name: String::from("여행"),
        created_ms: 100,
        place: None,
        instructions: String::new(),
    }
}

fn from_travel(line: ToWindow) -> ToWindow {
    ToWindow::From {
        topic: String::from("t1"),
        name: String::from("여행"),
        line: Box::new(line),
    }
}

fn asks(id: u64, at: i64) -> ToWindow {
    ToWindow::Ask {
        id,
        tool: String::from("run_shell"),
        input: String::from("{}"),
        at,
        face: None,
    }
}

fn says(text: &str, at: i64, before_card: bool) -> ToWindow {
    ToWindow::Reply {
        text: text.to_owned(),
        files: Vec::new(),
        at,
        before_card,
    }
}

async fn from_others(window: &mut Window, count: usize) -> Vec<ToWindow> {
    let mut lines = Vec::new();
    while lines.len() < count {
        if let line @ ToWindow::From { .. } = window.next().await.expect("a line") {
            lines.push(line);
        }
    }
    lines
}

#[tokio::test]
async fn a_topics_card_shows_in_the_default_conversation_after_its_words_and_closes_in_both() {
    let (channel, address, _inbox) = start().await;
    channel.set_topics(vec![travel()]);
    let mut main = Window::open(&address).await;
    let mut topic = Window::open(&address).await;
    let open = serde_json::to_string(&FromWindow::OpenTopic {
        topic: Some(String::from("t1")),
    })
    .expect("json");
    send(&mut topic.write, &open).await.expect("sent");
    while !matches!(topic.next().await, Some(ToWindow::Topic { .. })) {}

    channel
        .deliver(
            place_of_topic(Some("t1")),
            Content::parse("Nothing to ask yet").expect("words"),
        )
        .await
        .expect("delivered");
    channel
        .deliver_before_card(
            place_of_topic(Some("t1")),
            Content::parse("Two flights fit, so I ask before booking").expect("words"),
        )
        .await
        .expect("delivered");
    channel.ask(
        Some("t1"),
        7,
        String::from("book"),
        String::from("{}"),
        AskFace {
            title: String::from("Book"),
            settled: String::new(),
            rows: Vec::new(),
            cut: false,
            answerable: true,
            pc: None,
        },
    );
    channel.lapsed(None, 7);

    let lines = from_others(&mut main, 3).await;
    assert!(matches!(
        lines.as_slice(),
        [
            ToWindow::From { topic, name, line: words },
            ToWindow::From { line: card, .. },
            ToWindow::From { line: over, .. },
        ] if topic == "t1" && name == "여행"
            && matches!(words.as_ref(), ToWindow::Reply { text, before_card: true, .. }
                if text == "Two flights fit, so I ask before booking")
            && matches!(card.as_ref(), ToWindow::Ask { id: 7, .. })
            && matches!(over.as_ref(), ToWindow::Lapsed { id: 7 })
    ));
    loop {
        match topic.next().await.expect("a line") {
            ToWindow::Lapsed { id } => break assert_eq!(id, 7),
            ToWindow::From { .. } => panic!("the topic shows its own lines as they are"),
            _ => {}
        }
    }
}

#[tokio::test]
async fn a_window_opened_later_finds_each_waiting_card_of_a_topic_where_it_was_shown() {
    let (channel, address, _inbox) = start().await;
    channel.set_topics(vec![travel()]);
    let settled = ToWindow::Decided { id: 1, ok: true };
    channel.show_earlier(
        Some("t1"),
        &[
            asks(1, 10),
            settled,
            asks(2, 20),
            says("Is this the right hotel?", 110, false),
            asks(3, 120),
            ToWindow::Decided { id: 3, ok: false },
            says("Done", 125, false),
        ],
    );
    channel.show_earlier(None, &[says("one", 100, false), says("two", 130, false)]);

    let mut window = Window::open(&address).await;
    let mut lines = Vec::new();
    while lines.len() < 6 {
        if let line @ (ToWindow::From { .. } | ToWindow::Reply { .. }) =
            window.next().await.expect("a line")
        {
            lines.push(line);
        }
    }
    assert_eq!(
        lines,
        [
            from_travel(asks(2, 20)),
            says("one", 100, false),
            from_travel(says("Is this the right hotel?", 110, false)),
            from_travel(asks(3, 120)),
            from_travel(ToWindow::Decided { id: 3, ok: false }),
            says("two", 130, false),
        ]
    );
}

#[tokio::test]
async fn a_failed_topic_that_goes_on_takes_its_failure_out_of_the_default_conversation() {
    let (channel, address, _inbox) = start().await;
    channel.set_topics(vec![travel()]);
    let mut window = Window::open(&address).await;
    channel.failed(Some("t1"), Failure::Busy, String::from("busy"), None);
    channel
        .deliver(
            place_of_topic(Some("t1")),
            Content::parse("Here again").expect("words"),
        )
        .await
        .expect("delivered");

    let lines = from_others(&mut window, 2).await;
    assert!(matches!(&lines[0], ToWindow::From { line, .. }
        if matches!(line.as_ref(), ToWindow::ModelFailed { .. })));
    assert_eq!(lines[1], from_travel(ToWindow::Retried));
}

#[tokio::test]
async fn a_card_leaves_a_dot_on_the_default_conversation_only_and_none_once_seen() {
    let (channel, address, _inbox) = start().await;
    channel.set_topics(vec![travel()]);
    let mut window = Window::open(&address).await;
    say_watched(&mut window, true).await;
    let mut watched = channel.watched();
    becomes(&mut watched, true).await;
    channel.hub.publish(Some(String::from("t1")), &asks(7, 1));
    assert_eq!(dots(&channel), (false, false));

    say_watched(&mut window, false).await;
    becomes(&mut watched, false).await;
    channel.hub.publish(Some(String::from("t1")), &asks(8, 2));
    assert_eq!(dots(&channel), (true, false));

    say_watched(&mut window, true).await;
    becomes(&mut watched, true).await;
    assert_eq!(dots(&channel), (false, false));
}

fn dots(channel: &AppChannel) -> (bool, bool) {
    let state = channel.hub.topics_state();
    (state.unread.dots(None), state.unread.dots(Some("t1")))
}

#[tokio::test]
async fn words_only_a_topic_shows_leave_a_dot_there_until_a_card_brings_them_along() {
    let (channel, _address, _inbox) = start().await;
    channel.set_topics(vec![travel()]);
    let topic = Some(String::from("t1"));
    channel
        .hub
        .publish(topic.clone(), &says("항공권을 봤어요", 1, false));
    assert_eq!(dots(&channel), (false, true));

    channel.hub.publish(topic.clone(), &asks(7, 2));
    assert_eq!(dots(&channel), (true, false));

    channel
        .hub
        .publish(topic.clone(), &says("호텔도 봤어요", 3, false));
    channel
        .hub
        .publish(topic.clone(), &says("이 호텔로 할까요?", 4, false));
    channel.hub.publish(topic, &asks(8, 5));
    assert_eq!(
        dots(&channel),
        (true, true),
        "the first words show nowhere else"
    );
}

#[tokio::test]
async fn an_answer_seen_in_its_topic_leaves_no_dot_on_the_default_conversation() {
    let (channel, _address, _inbox) = start().await;
    channel.set_topics(vec![travel()]);
    channel.hub.publish(
        Some(String::from("t1")),
        &answers_the_default("비행기를 예약했어요", 1),
    );
    assert_eq!(dots(&channel), (true, false));

    channel.hub.watch(1, true, Some(String::from("t1")));

    assert_eq!(dots(&channel), (false, false));
}

fn answers_the_default(text: &str, at: i64) -> ToWindow {
    ToWindow::Traffic {
        channel: String::from("topic"),
        place: String::from("req:default:t1:1"),
        who: String::from("dotori"),
        text: text.to_owned(),
        at,
        files: Vec::new(),
        came: None,
        before_card: false,
    }
}

#[tokio::test]
async fn a_topics_answer_shows_in_the_default_conversation_without_being_told_again() {
    let (channel, address, _inbox) = start().await;
    channel.set_topics(vec![travel()]);
    let mut main = Window::open(&address).await;
    let topic = Some(String::from("t1"));
    let answer = answers_the_default("비행기를 예약했어요", 1);
    channel.hub.publish(topic.clone(), &answer);
    channel
        .hub
        .publish(topic.clone(), &says("따로 한 말", 2, false));
    channel.hub.publish(topic, &asks(7, 3));

    let expected = [
        from_travel(answer),
        from_travel(says("따로 한 말", 2, false)),
        from_travel(asks(7, 3)),
    ];
    assert_eq!(from_others(&mut main, 3).await, expected);

    let mut later = Window::open(&address).await;
    assert_eq!(from_others(&mut later, 3).await, expected);
}

#[tokio::test]
async fn an_answer_nobody_saw_leaves_its_dot_on_the_default_conversation() {
    let (channel, _address, _inbox) = start().await;
    channel.set_topics(vec![travel()]);
    channel.hub.publish(
        Some(String::from("t1")),
        &answers_the_default("비행기를 예약했어요", 1),
    );

    assert_eq!(dots(&channel), (true, false));
}
