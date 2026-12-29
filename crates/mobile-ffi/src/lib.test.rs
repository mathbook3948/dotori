use std::time::Duration;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::clock::now_ms;
use dotori_core::message::Incoming;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::time;

use super::*;

const WAIT: Duration = Duration::from_secs(5);

struct Collect(mpsc::UnboundedSender<Incoming>);

impl Inbox for Collect {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let _ = self.0.send(incoming);
        Box::pin(async { Ok(()) })
    }
}

struct Pc {
    hub: Arc<Hub>,
    keep: Arc<KeptInMemory>,
    identity: Identity,
    inbox: mpsc::UnboundedReceiver<Incoming>,
}

async fn pc() -> Pc {
    let (channel, _) = AppChannel::bind().expect("bound");
    let keep = Arc::new(KeptInMemory::default());
    let identity = Identity::generate().expect("key");
    let (hub, _heard) = Hub::start(HubConfig {
        identity: identity.clone(),
        device: String::from("desk"),
        name: String::from("Desk"),
        address: None,
        listen: Some("127.0.0.1:0".parse().expect("address")),
        keep: Arc::clone(&keep) as Arc<dyn Keep>,
    })
    .await
    .expect("started");
    channel.serve_windows(hub.windows().expect("windows"));
    let (tx, inbox) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let _ = channel.run(Arc::new(Collect(tx))).await;
    });
    Pc {
        hub,
        keep,
        identity,
        inbox,
    }
}

impl Pc {
    fn address(&self) -> String {
        self.hub.listening().expect("listening").to_string()
    }

    fn code(&self, addresses: Vec<String>) -> String {
        let until = u64::try_from(now_ms() / 1000).expect("after 1970") + 600;
        Code {
            public_key: self.identity.public,
            secret: self.keep.open_invite(until).expect("invite"),
            addresses,
        }
        .write()
        .expose()
        .clone()
    }
}

fn phone() -> Device {
    new_device(String::from("Phone")).expect("device")
}

async fn heard(line: &WindowLine) -> Value {
    loop {
        let next = time::timeout(WAIT, line.next())
            .await
            .expect("in time")
            .expect("a line");
        let next: Value = serde_json::from_str(&next).expect("json");
        if !matches!(next["kind"].as_str(), Some("live" | "working" | "pcs")) {
            return next;
        }
    }
}

#[tokio::test]
async fn a_phone_joins_by_code_then_talks_to_the_pc_in_window_lines() {
    let mut pc = pc().await;
    let phone = phone();
    let unreachable = String::from("127.0.0.1:9");
    let code = pc.code(vec![unreachable.clone(), pc.address()]);

    assert_eq!(
        code_addresses(code.clone()).expect("read"),
        vec![unreachable, pc.address()]
    );
    let joined = join(phone.clone(), code).await.expect("joined");

    assert_eq!(
        joined,
        JoinedPc {
            public_key: hex(&pc.identity.public),
            device: String::from("desk"),
            name: String::from("Desk"),
            address: pc.address(),
        }
    );
    let line = open(
        phone,
        joined.public_key,
        vec![String::from("127.0.0.1:9"), joined.address],
    )
    .await
    .expect("opened");
    assert_eq!(line.address(), pc.address());
    let said = json!({"kind": "say", "text": "hi from the phone"}).to_string();
    assert!(line.say(said));
    let incoming = time::timeout(WAIT, pc.inbox.recv())
        .await
        .expect("in time")
        .expect("pushed");
    assert_eq!(incoming.content.as_str(), "hi from the phone");
    let echo = heard(&line).await;
    assert_eq!(echo["kind"], "owner");
    assert_eq!(echo["text"], "hi from the phone");
    assert!(!line.say(String::from("{\"kind\":\"no such thing\"}")));
    let waiting = {
        let line = Arc::clone(&line);
        tokio::spawn(async move { line.next().await })
    };
    line.close();
    let ended = time::timeout(WAIT, waiting).await.expect("in time");
    assert_eq!(ended.expect("joined"), None);
    assert!(!line.say(json!({"kind": "say", "text": "after closing"}).to_string()));
}

#[tokio::test]
async fn unreadable_keys_and_codes_are_named() {
    let pc = pc().await;
    let mut phone = phone();

    assert_eq!(
        code_addresses(String::from("dotori://nothing")),
        Err(LinkError::Unreadable {
            what: String::from("code")
        })
    );
    let wrong_pc = open(phone.clone(), String::from("zz"), vec![pc.address()]).await;
    assert_eq!(
        wrong_pc.err(),
        Some(LinkError::Unreadable {
            what: String::from("PC key")
        })
    );
    phone.key = DeviceKey(Secret::new(String::from("not a key")));
    let joined = join(phone, pc.code(vec![pc.address()])).await;
    assert_eq!(
        joined,
        Err(LinkError::Unreadable {
            what: String::from("device key")
        })
    );
}

#[tokio::test]
async fn a_phone_that_never_joined_is_refused() {
    let pc = pc().await;

    let opened = open(phone(), hex(&pc.identity.public), vec![pc.address()]).await;

    assert!(matches!(opened, Err(LinkError::Refused { .. })));
}

#[tokio::test]
async fn a_phone_the_owner_took_away_is_told_so() {
    let pc = pc().await;
    let phone = phone();
    let joined = join(phone.clone(), pc.code(vec![pc.address()]))
        .await
        .expect("joined");
    let key = hex(&read_key(&phone.key).expect("key").public);
    pc.keep
        .edit_book(&mut |book| book.remove(&key))
        .expect("written");

    let opened = open(phone, joined.public_key, vec![joined.address]).await;

    assert!(matches!(opened, Err(LinkError::Removed)));
}

#[test]
fn a_new_device_is_named_by_its_own_key() {
    let one = new_device(String::from("Phone")).expect("device");
    let other = new_device(String::from("Phone")).expect("device");
    let public = one.key.0.expose().split_once(':').expect("pair").1;
    assert_eq!(one.device, format!("phone-{}", &public[..DEVICE_BYTES * 2]));
    assert_ne!(one.device, other.device);
    assert_eq!(one.name, "Phone");
}

#[test]
fn a_reply_crosses_as_the_blocks_a_window_draws() {
    let read: Value = serde_json::from_str(&blocks(String::from(
        "# Plan\n\n- **one** *two* ~~three~~ `a`\n\n```\nx\n```\n| A | B |\n|:-|-:|\n| 1 | 2 |",
    )))
    .expect("json");
    let run = |text: &str, bold: bool, italic: bool, strike: bool, code: bool| json!({ "text": text, "bold": bold, "italic": italic, "strike": strike, "code": code, "link": null });
    assert_eq!(
        read,
        json!([
            { "kind": "heading", "words": [[run("Plan", false, false, false, false)]] },
            { "kind": "gap" },
            {
                "kind": "item",
                "depth": 0,
                "mark": "•",
                "words": [
                    [run("one", true, false, false, false)],
                    [run("two", false, true, false, false)],
                    [run("three", false, false, true, false)],
                    [run("a", false, false, false, true)],
                ]
            },
            { "kind": "gap" },
            { "kind": "code", "lines": ["x"] },
            {
                "kind": "table",
                "columns": ["start", "end"],
                "head": [[[run("A", false, false, false, false)]], [[run("B", false, false, false, false)]]],
                "rows": [[[[run("1", false, false, false, false)]], [[run("2", false, false, false, false)]]]],
            },
        ])
    );
}

#[test]
fn a_link_crosses_with_the_page_it_leads_to() {
    let links = |read: String| -> Vec<Value> {
        let read: Value = serde_json::from_str(&read).expect("json");
        read[0]["words"]
            .as_array()
            .expect("words")
            .iter()
            .map(|word| json!([word[0]["text"], word[0]["link"]]))
            .collect()
    };
    let page = "https://example.com";
    let text = "[Menu](https://example.com) **https://example.com**";
    assert_eq!(
        links(blocks(String::from(text))),
        [json!(["Menu", page]), json!([page, page])]
    );
    assert_eq!(
        links(typed(String::from("**a** https://example.com"))),
        [json!(["**a**", null]), json!([page, page])]
    );
}

#[test]
fn words_the_phone_seals_open_with_the_same_seal_and_place_alone() {
    let text = String::from;
    let seal = new_seal().expect("seal");
    let sealed = seal_words(seal.clone(), text("work"), text("dentist at three")).expect("sealed");
    assert!(!sealed.contains("dentist"));
    assert_eq!(
        open_words(seal.clone(), text("work"), sealed.clone()),
        Some(text("dentist at three")),
    );
    assert_eq!(open_words(seal, text("trip"), sealed.clone()), None);
    assert_eq!(
        open_words(new_seal().expect("seal"), text("work"), sealed),
        None
    );
    assert_eq!(seal_words(text("short"), text("work"), text("words")), None);
}

#[test]
fn a_notice_sealed_with_a_new_seal_opens_on_the_phone() {
    let seal = new_seal().expect("seal");
    let preview = notice::Preview {
        tag: String::from("reply"),
        title: String::from("dotori"),
        body: String::from("Done"),
    };
    let sealed = notice::seal(&Secret::new(seal.clone()), &preview).expect("sealed");
    let opened = open_notice(seal, sealed).expect("opened");
    assert_eq!(
        serde_json::from_str::<Value>(&opened).expect("json"),
        json!({ "tag": "reply", "title": "dotori", "body": "Done" })
    );
    assert_eq!(
        open_notice(new_seal().expect("seal"), String::from("AAAA")),
        None
    );
}
