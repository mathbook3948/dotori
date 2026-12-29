use std::time::Duration;

use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Keep;
use dotori_link::seal;
use dotori_secret::Secret;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time;

use super::*;
use crate::home::Home;
use crate::pc_store::PcStore;

const WAIT: Duration = Duration::from_secs(5);
const PHONE: &str = "aa";

struct Scratch(Home);

impl Scratch {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("dotori-phones-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Self(Home { root })
    }

    fn store(&self) -> PcStore {
        PcStore::new(&self.0)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0.root);
    }
}

fn seat(pusher: Pusher) -> Seat {
    Seat {
        address: Secret::from("ExponentPushToken[phone]"),
        seal: seal::new_seal().expect("seal"),
        pusher,
    }
}

fn preview() -> Preview {
    Preview {
        tag: String::from("ask:7"),
        title: String::from("Run a command?"),
        body: String::from("Clean the downloads folder"),
    }
}

fn opened(message: &Value, seat: &Seat) -> Option<Preview> {
    let sealed = message.pointer("/data/sealed")?.as_str()?;
    notice::open(&seat.seal, sealed)
}

#[test]
fn an_apple_push_shows_a_stand_in_until_the_phone_opens_the_sealed_words() {
    let seat = seat(Pusher::Apple);
    let message = message(&seat, &preview()).expect("message");
    assert_eq!(message["to"], "ExponentPushToken[phone]");
    assert_eq!(message["mutableContent"], true);
    assert_eq!(message["body"], words().chat.sealed_notice);
    assert!(!message.to_string().contains("downloads"));
    assert_eq!(opened(&message, &seat), Some(preview()));
}

#[test]
fn a_google_push_carries_only_the_sealed_words() {
    let seat = seat(Pusher::Google);
    let message = message(&seat, &preview()).expect("message");
    assert_eq!(message.get("title"), None);
    assert_eq!(message.get("body"), None);
    assert_eq!(message["priority"], "high");
    assert!(!message.to_string().contains("Run a command"));
    assert_eq!(opened(&message, &seat), Some(preview()));
}

#[test]
fn a_phone_expo_no_longer_knows_is_found_in_the_answer() {
    let phones = [String::from("aa"), String::from("bb")];
    let answer = r#"{"data":[{"status":"ok","id":"1"},
        {"status":"error","details":{"error":"DeviceNotRegistered"}}]}"#;
    assert_eq!(gone(&phones, answer), vec![String::from("bb")]);
    assert!(gone(&phones, "not json").is_empty());
}

#[test]
fn a_seat_is_kept_until_the_phone_takes_it_back() {
    let scratch = Scratch::new("kept");
    let store = scratch.store();
    let apple = seat(Pusher::Apple);
    store
        .keep_seat(PHONE, Some(&seat(Pusher::Google)))
        .expect("kept");
    store.keep_seat(PHONE, Some(&apple)).expect("kept");
    assert_eq!(
        scratch.store().seats().expect("read"),
        vec![(String::from(PHONE), apple)]
    );
    store.keep_seat(PHONE, None).expect("forgot");
    assert!(store.seats().expect("read").is_empty());
}

async fn expo(answer: &'static str) -> (String, oneshot::Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address");
    let (sent, heard) = oneshot::channel();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut read = Vec::new();
        let mut chunk = [0_u8; 4096];
        let body = loop {
            let n = stream.read(&mut chunk).await.expect("read");
            read.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&read).to_string();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                if body.len() >= length {
                    break body.to_owned();
                }
            }
        };
        let reply = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
             connection: close\r\n\r\n{answer}",
            answer.len()
        );
        stream.write_all(reply.as_bytes()).await.expect("answered");
        let _ = sent.send(serde_json::from_str(&body).expect("json"));
    });
    (format!("http://{address}/--/api/v2/push/send"), heard)
}

fn approve(store: &PcStore, phone: &str) {
    store
        .edit_book(&mut |book| {
            book.approve(Peer {
                device: String::from("phone"),
                public_key: phone.to_owned(),
                since: 1,
                heard: 1,
                window: true,
                ..Peer::default()
            })
        })
        .expect("approved");
}

fn phones(store: &PcStore, endpoint: &str) -> Phones {
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let seats = Seats::new(Arc::clone(&app), store.clone());
    Phones::new(app, seats, endpoint)
}

#[tokio::test]
async fn a_sleeping_phone_is_pushed_the_sealed_notice() {
    let scratch = Scratch::new("pushed");
    let store = scratch.store();
    approve(&store, PHONE);
    let seat = seat(Pusher::Google);
    store.keep_seat(PHONE, Some(&seat)).expect("kept");
    let (endpoint, heard) = expo(r#"{"data":[{"status":"ok","id":"1"}]}"#).await;
    let phones = phones(&store, &endpoint);

    phones.show("ask:7", "Run a command?", "Clean the downloads folder");

    let sent = time::timeout(WAIT, heard)
        .await
        .expect("in time")
        .expect("sent");
    let messages = sent.as_array().expect("a list");
    assert_eq!(messages.len(), 1);
    assert_eq!(opened(&messages[0], &seat), Some(preview()));
}

#[tokio::test]
async fn a_phone_taken_away_is_never_pushed() {
    let scratch = Scratch::new("away");
    let store = scratch.store();
    store
        .keep_seat(PHONE, Some(&seat(Pusher::Apple)))
        .expect("kept");
    let phones = phones(&store, "http://127.0.0.1:9/never");
    assert!(phones.asleep().is_empty());
}

#[tokio::test]
async fn a_phone_expo_no_longer_knows_loses_its_seat() {
    let scratch = Scratch::new("gone");
    let store = scratch.store();
    approve(&store, PHONE);
    store
        .keep_seat(PHONE, Some(&seat(Pusher::Apple)))
        .expect("kept");
    let (endpoint, heard) =
        expo(r#"{"data":[{"status":"error","details":{"error":"DeviceNotRegistered"}}]}"#).await;
    let phones = phones(&store, &endpoint);

    phones.show("reply", "dotori", "Done");

    time::timeout(WAIT, heard)
        .await
        .expect("in time")
        .expect("sent");
    time::timeout(WAIT, async {
        while !store.seats().expect("read").is_empty() {
            time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the seat goes");
}
