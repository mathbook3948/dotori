use std::io::Read;
use std::io::Write;
use std::net::TcpStream;

use super::*;

fn home(name: &str) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-front-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    Home { root }
}

#[test]
fn another_launch_raises_the_open_window() {
    let home = home("raises");
    let (raised, mut told) = mpsc::unbounded_channel();
    let _front = Front::open(&home, Which::Chat, raised).expect("listens");

    assert!(raise(&home, Which::Chat));
    told.blocking_recv().expect("raised");

    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_launch_with_no_window_to_raise_opens_one() {
    let home = home("none");

    assert!(!raise(&home, Which::Chat));

    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn the_address_goes_when_the_window_closes() {
    let home = home("closes");
    let (raised, _told) = mpsc::unbounded_channel();
    let front = Front::open(&home, Which::Chat, raised).expect("listens");
    assert!(home.window_front(Which::Chat.name()).exists());

    drop(front);

    assert!(!home.window_front(Which::Chat.name()).exists());
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_launch_that_did_not_read_the_address_does_not_raise_the_window() {
    let home = home("token");
    let (raised, mut told) = mpsc::unbounded_channel();
    let _front = Front::open(&home, Which::Chat, raised).expect("listens");
    let address = Door::read(&home.window_front(Which::Chat.name())).expect("address");

    let target = SocketAddr::from(([127, 0, 0, 1], address.port));
    let mut stream = TcpStream::connect_timeout(&target, CONNECT_WAIT).expect("connects");
    stream.write_all(b"not the token\n").expect("writes");
    let mut reply = Vec::new();
    let _ = stream.read_to_end(&mut reply);

    assert!(reply.is_empty(), "the window answers only its own launch");
    assert!(told.try_recv().is_err(), "the window stays where it is");
    let _ = fs::remove_dir_all(&home.root);
}
