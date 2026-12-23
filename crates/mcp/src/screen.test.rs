use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;

use dotori_link::door;
use dotori_link::door::Door;
use dotori_link::door::Name;

use super::*;

const WAIT: Duration = Duration::from_secs(5);

async fn served() -> (Arc<Screen>, mpsc::UnboundedReceiver<Ask>, Door) {
    let (screen, asks) = Screen::new();
    let (door, doorway) = door::open(Name::BrowserScreen).expect("opened");
    tokio::spawn(Arc::clone(&screen).serve(doorway.admit().expect("admitting")));
    (screen, asks, door)
}

async fn next_line(lines: &mut BufReader<tokio::net::tcp::OwnedReadHalf>) -> Value {
    let mut line = String::new();
    time::timeout(WAIT, lines.read_line(&mut line))
        .await
        .expect("in time")
        .expect("read");
    serde_json::from_str(line.trim()).expect("json")
}

#[tokio::test]
async fn a_window_with_the_token_sees_the_state_and_frames_and_is_heard() {
    let (screen, mut asks, door) = served().await;
    screen.update(json!({ "url": "https://example.com/", "asked": "log in to the bank" }));
    let stream = door.dial().await.expect("dialed");
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read);
    write.write_all(b"{}\n").await.expect("sent");

    let state = next_line(&mut lines).await;
    assert_eq!(state["kind"], "state");
    assert_eq!(state["asked"], "log in to the bank");
    assert_eq!(
        time::timeout(WAIT, asks.recv()).await.expect("in time"),
        Some(Ask::Watch(true))
    );
    assert!(screen.watched());

    screen.frame("AAAA", 1280.0, 800.0, "page-1");
    let frame = next_line(&mut lines).await;
    assert_eq!(frame["kind"], "frame");
    assert_eq!(frame["jpeg"], "AAAA");
    assert_eq!(frame["view"], "page-1");
    screen.pointer(10.0, 20.0);
    assert_eq!(next_line(&mut lines).await["kind"], "pointer");

    write
        .write_all(b"{\"kind\":\"take\"}\n{\"kind\":\"text\",\"text\":\"\xed\x95\x9c\"}\n")
        .await
        .expect("sent");
    assert_eq!(
        time::timeout(WAIT, asks.recv()).await.expect("in time"),
        Some(Ask::Take)
    );
    assert_eq!(
        time::timeout(WAIT, asks.recv()).await.expect("in time"),
        Some(Ask::Input(json!({ "kind": "text", "text": "한" })))
    );

    drop(write);
    drop(lines);
    assert_eq!(
        time::timeout(WAIT, asks.recv()).await.expect("in time"),
        Some(Ask::Watch(false))
    );
    assert!(!screen.watched());
}

async fn window_on(
    door: &Door,
) -> (
    BufReader<tokio::net::tcp::OwnedReadHalf>,
    tokio::net::tcp::OwnedWriteHalf,
) {
    let stream = door.dial().await.expect("dialed");
    let (read, mut write) = stream.into_split();
    write.write_all(b"{}\n").await.expect("sent");
    let mut lines = BufReader::new(read);
    assert_eq!(next_line(&mut lines).await["kind"], "state");
    (lines, write)
}

async fn watching(screen: &Screen, windows: usize) {
    time::timeout(WAIT, async {
        while screen.watching.load(Ordering::SeqCst) != windows {
            time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("in time");
}

#[tokio::test]
async fn a_window_that_comes_while_another_watches_a_still_page_sees_its_picture() {
    let (screen, _asks, door) = served().await;
    screen.update(json!({ "view": "page-1" }));
    let (mut first, _first_write) = window_on(&door).await;
    watching(&screen, 1).await;
    screen.frame("AAAA", 1280.0, 800.0, "page-1");
    assert_eq!(next_line(&mut first).await["jpeg"], "AAAA");

    let (mut second, _second_write) = window_on(&door).await;

    let frame = next_line(&mut second).await;
    assert_eq!(frame["kind"], "frame");
    assert_eq!(frame["jpeg"], "AAAA");
    assert_eq!(frame["view"], "page-1");
}

#[tokio::test]
async fn a_window_that_comes_later_is_not_shown_a_picture_of_another_page() {
    let (screen, _asks, door) = served().await;
    screen.update(json!({ "view": "page-1" }));
    let (mut first, _first_write) = window_on(&door).await;
    watching(&screen, 1).await;
    screen.frame("AAAA", 1280.0, 800.0, "page-1");
    assert_eq!(next_line(&mut first).await["jpeg"], "AAAA");
    screen.update(json!({ "view": "page-2" }));

    let (mut second, _second_write) = window_on(&door).await;
    watching(&screen, 2).await;
    screen.pointer(1.0, 2.0);

    assert_eq!(next_line(&mut second).await["kind"], "pointer");
}

#[tokio::test]
async fn a_picture_from_before_every_window_left_is_not_shown_again() {
    let (screen, _asks, door) = served().await;
    screen.update(json!({ "view": "page-1" }));
    let (mut first, first_write) = window_on(&door).await;
    watching(&screen, 1).await;
    screen.frame("AAAA", 1280.0, 800.0, "page-1");
    assert_eq!(next_line(&mut first).await["jpeg"], "AAAA");
    drop(first_write);
    drop(first);
    watching(&screen, 0).await;
    screen.frame("BBBB", 1280.0, 800.0, "page-1");

    let (_third, _third_write) = window_on(&door).await;
    watching(&screen, 1).await;
    let (mut fourth, _fourth_write) = window_on(&door).await;
    watching(&screen, 2).await;
    screen.pointer(1.0, 2.0);

    assert_eq!(next_line(&mut fourth).await["kind"], "pointer");
}

#[tokio::test]
async fn a_long_text_the_owner_pastes_is_heard_whole_and_the_window_stays() {
    let (_screen, mut asks, door) = served().await;
    let stream = door.dial().await.expect("dialed");
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read);
    write.write_all(b"{}\n").await.expect("sent");
    assert_eq!(next_line(&mut lines).await["kind"], "state");
    assert_eq!(
        time::timeout(WAIT, asks.recv()).await.expect("in time"),
        Some(Ask::Watch(true))
    );
    let pasted = "붙여 넣은 글 \"한 줄\"\n".repeat(12_000);

    for line in dotori_link::screen::ScreenLine::texts(&pasted) {
        write
            .write_all(format!("{line}\n").as_bytes())
            .await
            .expect("sent");
    }
    write
        .write_all(b"{\"kind\":\"give\"}\n")
        .await
        .expect("sent");

    let mut heard = String::new();
    loop {
        match time::timeout(WAIT, asks.recv()).await.expect("in time") {
            Some(Ask::Input(line)) => heard.push_str(line["text"].as_str().expect("text")),
            Some(Ask::Give(_)) => break,
            other => panic!("{other:?}"),
        }
    }
    assert!(heard == pasted);
}

#[tokio::test]
async fn a_window_without_the_secret_gets_nothing() {
    let (_screen, mut asks, door) = served().await;
    let guess = Door {
        secret: dotori_secret::Secret::from("guess"),
        ..door
    };

    assert!(guess.dial().await.is_err());
    assert!(asks.try_recv().is_err());
}

#[test]
fn only_known_asks_are_taken() {
    assert_eq!(ask_of(r#"{"kind":"give"}"#), Some(Ask::Give(None)));
    assert_eq!(
        ask_of(r#"{"kind":"give","ask":4}"#),
        Some(Ask::Give(Some(4)))
    );
    assert!(matches!(
        ask_of(r#"{"kind":"auth","username":"owner","password":"secret"}"#),
        Some(Ask::Input(_))
    ));
    assert!(matches!(
        ask_of(r#"{"kind":"size","width":900,"height":600,"scale":2}"#),
        Some(Ask::Input(_))
    ));
    for &kind in ScreenLine::ALL {
        let line = kind.line(json!({ "id": 3, "later": true })).to_string();
        assert!(ask_of(&line).is_some(), "{line}");
    }
    assert_eq!(ask_of(r#"{"kind":"watch"}"#), None);
    assert_eq!(ask_of("not json"), None);
}

#[tokio::test]
async fn a_quiet_listener_sees_each_state_but_no_frames_and_is_not_a_window() {
    let (screen, mut asks, door) = served().await;
    let stream = door.dial().await.expect("dialed");
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read);
    write.write_all(b"{\"quiet\":true}\n").await.expect("sent");

    assert_eq!(next_line(&mut lines).await["mode"], "idle");
    screen.frame("AAAA", 1280.0, 800.0, "page-1");
    screen.update(json!({ "card": { "id": 7, "kind": "log_in" } }));
    let state = next_line(&mut lines).await;
    assert_eq!(state["kind"], "state");
    assert_eq!(state["card"]["id"], 7);
    assert!(!screen.watched());

    write
        .write_all(
            b"{\"kind\":\"fill\",\"id\":7,\"press\":3,\"values\":[]}\n{\"kind\":\"take\"}\n{\"kind\":\"fill\",\"id\":7,\"allow\":true,\"account\":1,\"later\":true}\n",
        )
        .await
        .expect("sent");
    assert_eq!(
        time::timeout(WAIT, asks.recv()).await.expect("in time"),
        Some(Ask::Input(json!({
            "kind": "fill",
            "id": 7,
            "allow": true,
            "trust": false,
            "account": 1,
        })))
    );
    assert!(asks.try_recv().is_err());
}

#[test]
fn a_size_from_a_window_is_kept_within_what_a_screen_can_be() {
    assert_eq!(
        Fit::of(&json!({ "width": 899.6, "height": 600, "scale": 2 })),
        Some(Fit {
            width: 900,
            height: 600,
            scale: 2.0
        })
    );
    assert_eq!(
        Fit::of(&json!({ "width": 1, "height": 1e9, "scale": 99 })),
        Some(Fit {
            width: 160,
            height: 4320,
            scale: 4.0
        })
    );
    assert_eq!(
        Fit::of(&json!({ "width": 800, "height": 600 })),
        Some(Fit {
            width: 800,
            height: 600,
            scale: 1.0
        })
    );
    assert_eq!(Fit::of(&json!({ "width": 800 })), None);
}

#[test]
fn a_fit_is_kept_until_it_changes() {
    let (screen, _) = Screen::new();
    let fit = Fit {
        width: 900,
        height: 600,
        scale: 2.0,
    };

    assert!(screen.set_fit(Some(fit)));
    assert!(!screen.set_fit(Some(fit)));
    assert_eq!(screen.fit(), Some(fit));
    assert!(screen.set_fit(None));
    assert_eq!(screen.fit(), None);
}

#[tokio::test]
async fn a_window_too_slow_for_the_frames_still_gets_the_newest_state() {
    let (screen, mut asks, door) = served().await;
    let stream = door.dial().await.expect("dialed");
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read);
    write.write_all(b"{}\n").await.expect("sent");
    assert_eq!(next_line(&mut lines).await["kind"], "state");
    assert_eq!(
        time::timeout(WAIT, asks.recv()).await.expect("in time"),
        Some(Ask::Watch(true))
    );
    let picture = "A".repeat(1024 * 1024);
    let flood = |screen: &Screen| {
        for _ in 0..40 {
            screen.frame(&picture, 1280.0, 800.0, "page-1");
        }
    };

    flood(&screen);
    time::sleep(Duration::from_millis(100)).await;
    screen.update(json!({ "asked": "log in to the bank", "ask": 3 }));
    flood(&screen);

    let mut asked = None;
    while asked.is_none() {
        let line = next_line(&mut lines).await;
        if line["kind"] == "state" {
            asked = line["asked"].as_str().map(str::to_owned);
        }
    }
    assert_eq!(asked.as_deref(), Some("log in to the bank"));
}

#[test]
fn a_page_fills_the_owners_window_at_the_width_it_is_laid_out_at() {
    let window = Fit {
        width: 1040,
        height: 650,
        scale: 2.0,
    };
    assert_eq!(window.over(1280.0), (800, 1.625));
    assert_eq!(
        Fit {
            scale: 1.0,
            ..window
        }
        .over(1280.0),
        (800, 1.0),
        "never fewer pixels than CSS pixels"
    );
    assert_eq!(window.over(520.0), (325, 4.0), "nor more than a screen has");
}
