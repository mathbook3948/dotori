use std::io::Read;
use std::io::Write;
use std::net::TcpStream;

use super::*;

fn home(name: &str) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-front-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    Home { root }
}

fn sent(home: &Home, line: &[u8]) -> Vec<u8> {
    let address = Door::read(&home.windows_front()).expect("address");
    let target = SocketAddr::from(([127, 0, 0, 1], address.port));
    let mut stream = TcpStream::connect_timeout(&target, CONNECT_WAIT).expect("connects");
    stream.write_all(line).expect("writes");
    let mut reply = Vec::new();
    let _ = stream.read_to_end(&mut reply);
    reply
}

fn showing(mut asks: mpsc::UnboundedReceiver<Ask>, shown: bool) -> std_mpsc::Receiver<Which> {
    let (asked, heard) = std_mpsc::channel();
    thread::spawn(move || {
        while let Some(ask) = asks.blocking_recv() {
            let _ = asked.send(ask.which);
            if shown {
                ask.answer(true);
            }
        }
    });
    heard
}

#[test]
fn another_launch_hands_its_window_to_the_open_process() {
    let home = home("asks");
    let (asked, asks) = mpsc::unbounded_channel();
    let _front = Front::open(&home, asked).expect("listens");
    let heard = showing(asks, true);

    assert!(ask(&home, Which::Settings));
    assert!(ask(&home, Which::Chat));

    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [Which::Settings, Which::Chat]
    );
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_launch_whose_window_never_shows_is_not_told_it_did() {
    let home = home("unshown");
    let (asked, asks) = mpsc::unbounded_channel();
    let _front = Front::open(&home, asked).expect("listens");
    let heard = showing(asks, false);

    assert!(
        !ask(&home, Which::Chat),
        "a process that ends before showing the window leaves the launch to open it"
    );
    assert_eq!(heard.try_iter().next(), Some(Which::Chat));

    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_launch_with_no_process_to_ask_opens_its_window_itself() {
    let home = home("none");

    assert!(!ask(&home, Which::Chat));

    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn the_address_goes_when_the_last_window_closes() {
    let home = home("closes");
    let (asked, _told) = mpsc::unbounded_channel();
    let front = Front::open(&home, asked).expect("listens");
    assert!(home.windows_front().exists());

    drop(front);

    assert!(!home.windows_front().exists());
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_launch_that_did_not_read_the_address_gets_no_window() {
    let home = home("token");
    let (asked, mut told) = mpsc::unbounded_channel();
    let _front = Front::open(&home, asked).expect("listens");

    let reply = sent(&home, b"not-the-token chat\n");

    assert!(
        reply.is_empty(),
        "the process answers only its own launches"
    );
    assert!(told.try_recv().is_err(), "no window opens");
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_launch_that_names_no_window_gets_none() {
    let home = home("unnamed");
    let (asked, mut told) = mpsc::unbounded_channel();
    let _front = Front::open(&home, asked).expect("listens");
    let token = Door::read(&home.windows_front()).expect("address").token;

    let reply = sent(&home, format!("{token} terminal\n").as_bytes());

    assert!(
        reply.is_empty(),
        "only a window dotori has can be asked for"
    );
    assert!(told.try_recv().is_err(), "no window opens");
    let _ = fs::remove_dir_all(&home.root);
}
