use std::fs;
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
    let address = Door::read(&PcStore::new(home), door::WINDOWS).expect("address");
    let target = SocketAddr::from(([127, 0, 0, 1], address.port));
    let mut stream = TcpStream::connect_timeout(&target, CONNECT_WAIT).expect("connects");
    stream.write_all(line).expect("writes");
    let mut reply = Vec::new();
    let _ = stream.read_to_end(&mut reply);
    reply
}

fn showing(
    mut asks: mpsc::UnboundedReceiver<Ask>,
    answer: Option<Shown>,
) -> std_mpsc::Receiver<Which> {
    let (asked, heard) = std_mpsc::channel();
    thread::spawn(move || {
        while let Some(ask) = asks.blocking_recv() {
            let _ = asked.send(ask.which);
            if let Some(shown) = answer {
                ask.answer(shown);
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
    let heard = showing(asks, Some(Shown::Yes));

    assert_eq!(ask(&home, Which::Settings), Some(Shown::Yes));
    assert_eq!(ask(&home, Which::Chat), Some(Shown::Yes));

    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [Which::Settings, Which::Chat]
    );
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_process_ending_with_its_last_window_tells_the_launch_so() {
    let home = home("closing");
    let (asked, asks) = mpsc::unbounded_channel();
    let _front = Front::open(&home, asked).expect("listens");
    let _heard = showing(asks, Some(Shown::Closing));

    assert_eq!(ask(&home, Which::Chat), Some(Shown::Closing));

    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn an_ask_the_process_drops_unanswered_means_it_is_ending() {
    let home = home("dropped");
    let (asked, asks) = mpsc::unbounded_channel();
    let _front = Front::open(&home, asked).expect("listens");
    let _heard = showing(asks, None);

    assert_eq!(
        ask(&home, Which::Chat),
        Some(Shown::Closing),
        "a process that drops the ask never tells the launch a window shows"
    );

    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_launch_with_no_process_to_ask_opens_its_window_itself() {
    let home = home("none");

    assert_eq!(ask(&home, Which::Chat), None);

    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn the_address_goes_when_the_last_window_closes() {
    let home = home("closes");
    let (asked, _told) = mpsc::unbounded_channel();
    let front = Front::open(&home, asked).expect("listens");
    let store = PcStore::new(&home);
    assert!(store.door(door::WINDOWS).expect("read").is_some());

    drop(front);

    assert!(store.door(door::WINDOWS).expect("read").is_none());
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
    let token = Door::read(&PcStore::new(&home), door::WINDOWS)
        .expect("address")
        .token;

    let reply = sent(&home, format!("{} terminal\n", token.expose()).as_bytes());

    assert!(
        reply.is_empty(),
        "only a window dotori has can be asked for"
    );
    assert!(told.try_recv().is_err(), "no window opens");
    let _ = fs::remove_dir_all(&home.root);
}
