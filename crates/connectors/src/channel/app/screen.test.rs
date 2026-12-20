use std::time::Duration;

use dotori_link::window::ToWindow;
use dotori_secret::Secret;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time;

use super::Asked;
use super::ScreenDoor;
use super::Watch;

const WAIT: Duration = Duration::from_secs(5);
const STATE: &str = r#"{"kind":"state","mode":"agent"}"#;

fn frame(n: u32) -> String {
    format!(r#"{{"kind":"frame","jpeg":"{n}","width":1,"height":1}}"#)
}

async fn screen() -> (TcpListener, ScreenDoor) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let door = ScreenDoor::new(move || Some((port, Secret::new(String::from("door-token")))));
    (listener, door)
}

async fn accepted(listener: &TcpListener) -> BufReader<TcpStream> {
    let (stream, _) = time::timeout(WAIT, listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut stream = BufReader::new(stream);
    let hello = read(&mut stream).await;
    assert_eq!(hello, r#"{"token":"door-token"}"#);
    stream
}

async fn read(stream: &mut BufReader<TcpStream>) -> String {
    let mut line = String::new();
    time::timeout(WAIT, stream.read_line(&mut line))
        .await
        .unwrap()
        .unwrap();
    line.trim().to_owned()
}

async fn write(stream: &mut BufReader<TcpStream>, line: &str) {
    stream
        .get_mut()
        .write_all(format!("{line}\n").as_bytes())
        .await
        .unwrap();
}

async fn heard(out: &mut mpsc::UnboundedReceiver<String>) -> ToWindow {
    let line = time::timeout(WAIT, out.recv()).await.unwrap().unwrap();
    serde_json::from_str(&line).unwrap()
}

fn screen_line(line: &str) -> ToWindow {
    ToWindow::Screen {
        line: line.to_owned(),
    }
}

#[tokio::test]
async fn a_window_hears_the_screen_and_writes_to_it() {
    let (listener, door) = screen().await;
    let (out, mut lines) = mpsc::unbounded_channel();
    let watch = Watch::start(door, out);
    let mut stream = accepted(&listener).await;
    write(&mut stream, STATE).await;
    assert_eq!(heard(&mut lines).await, screen_line(STATE));
    watch.ask(Asked::Line(String::from(
        r#"{"kind":"fill","id":3,"later":true}"#,
    )));
    assert_eq!(
        read(&mut stream).await,
        r#"{"kind":"fill","id":3,"later":true}"#
    );
}

#[tokio::test]
async fn pictures_go_one_at_a_time_and_only_the_newest() {
    let (listener, door) = screen().await;
    let (out, mut lines) = mpsc::unbounded_channel();
    let watch = Watch::start(door, out);
    let mut stream = accepted(&listener).await;
    write(&mut stream, &frame(1)).await;
    write(&mut stream, &frame(2)).await;
    write(&mut stream, STATE).await;
    assert_eq!(heard(&mut lines).await, screen_line(STATE));
    watch.ask(Asked::NextFrame);
    assert_eq!(heard(&mut lines).await, screen_line(&frame(2)));
    write(&mut stream, &frame(3)).await;
    write(&mut stream, STATE).await;
    assert_eq!(heard(&mut lines).await, screen_line(STATE));
    watch.ask(Asked::NextFrame);
    assert_eq!(heard(&mut lines).await, screen_line(&frame(3)));
    watch.ask(Asked::NextFrame);
    write(&mut stream, &frame(4)).await;
    assert_eq!(heard(&mut lines).await, screen_line(&frame(4)));
}

#[tokio::test]
async fn a_screen_that_goes_away_says_so_and_is_watched_again() {
    let (listener, door) = screen().await;
    let (out, mut lines) = mpsc::unbounded_channel();
    let _watch = Watch::start(door, out);
    let stream = accepted(&listener).await;
    drop(stream);
    assert_eq!(heard(&mut lines).await, ToWindow::ScreenDown);
    let mut stream = accepted(&listener).await;
    write(&mut stream, STATE).await;
    assert_eq!(heard(&mut lines).await, screen_line(STATE));
}

#[tokio::test]
async fn a_line_that_would_split_in_two_is_not_written() {
    let (listener, door) = screen().await;
    let (out, mut lines) = mpsc::unbounded_channel();
    let watch = Watch::start(door, out);
    let mut stream = accepted(&listener).await;
    watch.ask(Asked::Line(String::from("{}\n{\"kind\":\"take\"}")));
    watch.ask(Asked::Line(String::from(r#"{"kind":"give"}"#)));
    assert_eq!(read(&mut stream).await, r#"{"kind":"give"}"#);
    write(&mut stream, STATE).await;
    assert_eq!(heard(&mut lines).await, screen_line(STATE));
}
