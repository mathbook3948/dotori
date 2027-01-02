use dotori_secret::Secret;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;

use super::*;
use crate::SECRET;
use crate::wire;
use crate::wire::Admit;

const CUT: usize = 700;

fn hello(name: &str) -> Hello {
    Hello {
        device: name.to_owned(),
        name: name.to_owned(),
        address: None,
        window: false,
        generation: None,
    }
}

async fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address");
    let (dialed, answered) = tokio::join!(TcpStream::connect(address), listener.accept());
    (dialed.expect("dialed"), answered.expect("answered").0)
}

async fn hear_once(window: &mut Window, stream: &mut TcpStream) -> Result<Vec<ToWindow>, Refused> {
    stream.write_all(&window.take()).await.expect("sent");
    let mut bytes = [0u8; CUT];
    let length = stream.read(&mut bytes).await.expect("read");
    assert!(length > 0, "the PC hung up");
    let heard = window.hear(&bytes[..length]);
    stream.write_all(&window.take()).await.expect("sent");
    heard
}

async fn open(window: &mut Window, stream: &mut TcpStream) -> Result<(), Refused> {
    while window.answered().is_none() {
        hear_once(window, stream).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_window_in_a_page_talks_with_a_pc_both_ways() {
    let me = Identity::generate().expect("me");
    let pc = Identity::generate().expect("pc");
    let (mut stream, answered) = pair().await;
    let mut window = Window::start(&me, &hello("page"), &pc.public, Start::Link).expect("started");
    assert!(!window.ping(), "nothing goes out before the PC answered");
    let my_key = me.public;
    let pc_hello = hello("desk");

    let (opened, line) = tokio::join!(
        open(&mut window, &mut stream),
        wire::answer(
            answered,
            &pc,
            |key, _| if *key == my_key {
                Admit::Yes
            } else {
                Admit::No
            },
            || None,
            &pc_hello,
        ),
    );
    opened.expect("opened");
    let (line, _) = line.expect("answered");
    assert_eq!(window.answered().map(|pc| pc.name.as_str()), Some("desk"));
    assert!(line.hello.window, "the PC knows it is a window");

    let (to_window, outgoing) = wire::outbox();
    let (heard, mut hearing) = mpsc::unbounded_channel();
    tokio::spawn(line.carry(outgoing, heard));
    let long = "도토리".repeat(60_000);
    let said: FromWindow =
        serde_json::from_value(serde_json::json!({ "kind": "say", "text": long })).expect("a line");
    assert!(window.ping());
    assert!(window.say(&said));
    stream.write_all(&window.take()).await.expect("sent");
    let arrived = hearing.recv().await.expect("heard");
    assert_eq!(arrived["text"].as_str().map(str::len), Some(long.len()));

    let unknown = serde_json::json!({ "kind": "from a newer version" });
    assert!(to_window.put(wire::encode(&unknown).expect("encoded")));
    assert!(to_window.put(wire::encode(&ToWindow::Live { at: 7 }).expect("encoded")));
    let mut lines = Vec::new();
    while lines.is_empty() {
        lines = hear_once(&mut window, &mut stream).await.expect("heard");
    }
    assert_eq!(lines, [ToWindow::Live { at: 7 }]);
}

#[tokio::test]
async fn a_window_joins_with_the_invites_secret_and_is_told_when_it_was_taken_away() {
    let me = Identity::generate().expect("me");
    let pc = Identity::generate().expect("pc");
    let secret = Secret::new([3u8; SECRET]);
    let pc_hello = hello("desk");
    for (start, admit, removed) in [
        (Start::Join(secret), Admit::Yes, false),
        (Start::Link, Admit::Removed, true),
    ] {
        let (mut stream, answered) = pair().await;
        let mut window = Window::start(&me, &hello("page"), &pc.public, start).expect("started");
        let (opened, _) = tokio::join!(
            open(&mut window, &mut stream),
            wire::answer(answered, &pc, |_, _| admit, || Some(secret), &pc_hello),
        );
        assert_eq!(opened == Err(Refused::Removed), removed);
        assert_eq!(opened.is_ok(), !removed);
        assert_eq!(window.ping(), !removed);
    }
}

#[test]
fn bytes_that_are_not_the_pcs_end_the_line() {
    let me = Identity::generate().expect("me");
    let pc = Identity::generate().expect("pc");
    let mut window = Window::start(&me, &hello("page"), &pc.public, Start::Link).expect("started");

    assert!(window.hear(&[0, 3, 1, 2, 3]).is_err());
    assert!(window.answered().is_none());
    assert!(window.hear(&[0, 1, 1]).is_err());
    assert!(window.hear(&[]).is_err());
}
