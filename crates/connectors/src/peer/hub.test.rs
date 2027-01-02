use std::collections::BTreeSet;

use dotori_link::Code;
use dotori_link::unhex;
use dotori_link::wire::Start;
use tokio::net::TcpStream;
use tokio::time;

use super::dialing::GREETING;
use super::dialing::spread;

use super::*;
use crate::peer::Peer;
use crate::peer::now;

struct Pc {
    config: HubConfig,
}

fn pc(name: &str, listen: bool) -> Pc {
    let config = HubConfig {
        identity: Identity::generate().expect("key"),
        device: name.to_owned(),
        name: format!("PC {name}"),
        address: None,
        listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
        keep: Arc::new(KeptInMemory::default()),
    };
    Pc { config }
}

fn hello(pc: &Pc) -> Hello {
    Hello {
        device: pc.config.device.clone(),
        name: pc.config.name.clone(),
        address: pc.config.address.clone(),
        window: false,
        generation: None,
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..200 {
        if done() {
            return;
        }
        time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} did not happen in time");
}

fn approved(keep: &dyn Keep, key: &[u8; KEY]) -> bool {
    keep.book().expect("book").find(&hex(key)).is_some()
}

#[tokio::test]
async fn a_pc_joins_with_a_code_and_then_the_two_stay_linked() {
    let a = pc("a", true);
    let b = pc("b", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let address = a_hub.listening().expect("listening").to_string();
    let secret = a.config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: a.config.identity.public,
        secret,
        addresses: Vec::new(),
    };

    let joined = join(
        &b.config.identity,
        &hello(&b),
        &code,
        std::slice::from_ref(&address),
        b.config.keep.as_ref(),
    )
    .await
    .expect("joined");

    assert_eq!(joined.device, "a");
    until("a approves b", || {
        approved(a.config.keep.as_ref(), &b.config.identity.public)
    })
    .await;
    assert!(a.config.keep.invite().is_none(), "an invite is used once");
    let used = join(
        &b.config.identity,
        &hello(&b),
        &code,
        std::slice::from_ref(&address),
        b.config.keep.as_ref(),
    )
    .await;
    assert!(used.is_err());

    let (b_hub, mut b_heard) = Hub::start(b.config.clone()).await.expect("b started");
    until("the two link", || {
        a_hub.linked().len() == 1 && b_hub.linked().len() == 1
    })
    .await;
    assert!(a_hub.send(&hex(&b.config.identity.public), json!({ "kind": "hi" })));
    let linked = b_heard.recv().await.expect("linked");
    assert_eq!(linked.message["kind"], "linked");
    let heard = b_heard.recv().await.expect("heard");
    assert_eq!(heard.device, "a");
    assert_eq!(heard.message["kind"], "hi");
    until("b keeps that a is linked", || {
        b.config
            .keep
            .seen()
            .peers
            .get(&hex(&a.config.identity.public))
            .is_some_and(|seen| seen.state == LinkState::Linked)
    })
    .await;
}

#[tokio::test]
async fn a_pc_that_listens_later_takes_a_join_at_the_first_address_that_answers() {
    let a = pc("a", false);
    let b = pc("b", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    assert_eq!(a_hub.listening(), None);
    let listening = a_hub
        .listen_at("127.0.0.1:0".parse().expect("address"))
        .await
        .expect("listens");
    assert_eq!(a_hub.listening(), Some(listening));
    let port_no_test_listens_on = String::from("127.0.0.1:1");
    let secret = a.config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: a.config.identity.public,
        secret,
        addresses: Vec::new(),
    };

    let joined = join(
        &b.config.identity,
        &hello(&b),
        &code,
        &[port_no_test_listens_on, listening.to_string()],
        b.config.keep.as_ref(),
    )
    .await
    .expect("joined");

    assert_eq!(joined.address, Some(listening.to_string()));
    a_hub.stop_listening();
    assert_eq!(a_hub.listening(), None);
    until("the port is let go", || {
        std::net::TcpListener::bind(listening).is_ok()
    })
    .await;
}

#[tokio::test]
async fn a_pc_learns_of_another_through_a_third_and_a_removal_unlinks_it() {
    let a = pc("a", true);
    let b = pc("b", false);
    let c = pc("c", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let address = a_hub.listening().expect("listening").to_string();
    for joiner in [&b, &c] {
        let secret = a.config.keep.open_invite(now() + 600).expect("invite");
        let code = Code {
            public_key: a.config.identity.public,
            secret,
            addresses: Vec::new(),
        };
        join(
            &joiner.config.identity,
            &hello(joiner),
            &code,
            std::slice::from_ref(&address),
            joiner.config.keep.as_ref(),
        )
        .await
        .expect("joined");
        until("a approves the joiner", || {
            approved(a.config.keep.as_ref(), &joiner.config.identity.public)
        })
        .await;
    }

    let (b_hub, _b_heard) = Hub::start(b.config.clone()).await.expect("b started");
    until("b learns of c", || {
        approved(b.config.keep.as_ref(), &c.config.identity.public)
    })
    .await;

    a.config
        .keep
        .edit_book(&mut |book| book.remove(&hex(&b.config.identity.public)))
        .expect("saved");
    until("a drops b", || a_hub.linked().is_empty()).await;
    drop(b_hub);
}

#[tokio::test]
async fn greetings_past_the_limit_are_hung_up_on_until_they_end() {
    let a = pc("a", true);
    let b = pc("b", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let address = a_hub.listening().expect("listening").to_string();
    let secret = a.config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: a.config.identity.public,
        secret,
        addresses: Vec::new(),
    };
    let mut silent = Vec::new();
    for _ in 0..GREETING {
        silent.push(TcpStream::connect(&address).await.expect("connected"));
    }
    time::sleep(Duration::from_millis(200)).await;

    let crowded = join(
        &b.config.identity,
        &hello(&b),
        &code,
        std::slice::from_ref(&address),
        b.config.keep.as_ref(),
    )
    .await;
    assert!(crowded.is_err());

    drop(silent);
    time::sleep(Duration::from_millis(200)).await;
    let joined = join(
        &b.config.identity,
        &hello(&b),
        &code,
        std::slice::from_ref(&address),
        b.config.keep.as_ref(),
    )
    .await
    .expect("joined");
    assert_eq!(joined.device, "a");
}

fn approve(keep: &dyn Keep, other: &Pc, address: Option<String>) {
    keep.edit_book(&mut |book| {
        book.approve(Peer {
            device: other.config.device.clone(),
            name: other.config.name.clone(),
            public_key: hex(&other.config.identity.public),
            address: address.clone(),
            since: now(),
            heard: now(),
            window: false,
        })
    })
    .expect("saved");
}

async fn joined(a: &Pc, b: &Pc, address: &str) {
    let secret = a.config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: a.config.identity.public,
        secret,
        addresses: Vec::new(),
    };
    join(
        &b.config.identity,
        &hello(b),
        &code,
        &[address.to_owned()],
        b.config.keep.as_ref(),
    )
    .await
    .expect("joined");
    until("a approves b", || {
        approved(a.config.keep.as_ref(), &b.config.identity.public)
    })
    .await;
}

fn filler() -> Value {
    json!({ "kind": "filler", "text": "도".repeat(400) })
}

#[tokio::test]
async fn a_pc_that_stops_reading_is_unlinked_and_sending_to_it_says_false() {
    let a = pc("a", true);
    let b = pc("b", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let address = a_hub.listening().expect("listening").to_string();
    joined(&a, &b, &address).await;
    let stream = TcpStream::connect(&address).await.expect("connected");
    let _unread = wire::dial(
        stream,
        &b.config.identity,
        &a.config.identity.public,
        Start::Link,
        &hello(&b),
    )
    .await
    .expect("dialed");
    until("a links b", || a_hub.linked().len() == 1).await;
    let b_key = hex(&b.config.identity.public);

    let mut queued = 0;
    while queued < 100_000 && a_hub.send(&b_key, filler()) {
        queued += 1;
        tokio::task::yield_now().await;
    }

    assert!(
        queued > wire::QUEUE_COUNT,
        "the socket and the queue both filled"
    );
    assert!(
        queued < 100_000,
        "a PC that stops reading is not queued for forever"
    );
    assert!(a_hub.linked().is_empty());
    assert!(!a_hub.send(&b_key, filler()));
    until("a marks b unlinked", || {
        a.config
            .keep
            .seen()
            .peers
            .get(&b_key)
            .is_some_and(|peer| peer.state == LinkState::Dropped)
    })
    .await;
}

#[tokio::test]
async fn a_pc_that_keeps_reading_stays_linked_through_more_messages_than_a_queue_holds() {
    let a = pc("a", true);
    let b = pc("b", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let address = a_hub.listening().expect("listening").to_string();
    joined(&a, &b, &address).await;
    let (b_hub, mut b_heard) = Hub::start(b.config.clone()).await.expect("b started");
    until("the two link", || {
        a_hub.linked().len() == 1 && b_hub.linked().len() == 1
    })
    .await;
    let b_key = hex(&b.config.identity.public);
    let total = 3 * wire::QUEUE_COUNT;

    for _ in 0..total {
        assert!(a_hub.send(&b_key, filler()));
        tokio::task::yield_now().await;
    }

    let mut heard = 0;
    while heard < total {
        let message = time::timeout(Duration::from_secs(10), b_heard.recv())
            .await
            .expect("heard in time")
            .expect("heard");
        if message.message["kind"] == "filler" {
            heard += 1;
        }
    }
    assert_eq!(a_hub.linked().len(), 1);
}

#[test]
fn redials_wait_twice_as_long_after_each_failure_up_to_a_minute() {
    let now = time::Instant::now();
    for random in [0, 12_345_678_901, u64::MAX] {
        let mut previous = None;
        for longest in [2, 4, 8, 16, 32, 60, 60] {
            let redial = Redial::after(previous, now, random);
            let waited = redial.at - now;
            let longest = Duration::from_secs(longest);
            assert!(
                waited >= longest / 2 && waited <= longest,
                "{waited:?} for {longest:?}"
            );
            previous = Some(redial);
        }
    }
}

#[test]
fn redials_are_spread_between_half_and_all_of_the_wait() {
    let wait = Duration::from_secs(8);

    let spreads: HashSet<Duration> = [0, 1, 1_000_000_007, u64::MAX / 3, u64::MAX]
        .into_iter()
        .map(|random| spread(wait, random))
        .collect();

    assert_eq!(spread(wait, 0), wait / 2);
    assert!(spreads.len() > 1);
    assert!(
        spreads
            .iter()
            .all(|waited| *waited >= wait / 2 && *waited <= wait)
    );
}

#[tokio::test]
async fn a_pc_that_was_unreachable_is_linked_soon_after_it_starts_listening() {
    let a = pc("a", false);
    let b = pc("b", false);
    let held = std::net::TcpListener::bind("127.0.0.1:0").expect("bound");
    let port = held.local_addr().expect("address").port();
    let a_config = HubConfig {
        listen: Some(SocketAddr::from(([127, 0, 0, 1], port))),
        ..a.config.clone()
    };
    approve(a.config.keep.as_ref(), &b, None);
    approve(
        b.config.keep.as_ref(),
        &a,
        Some(format!("127.0.0.1:{port}")),
    );
    let (b_hub, _b_heard) = Hub::start(b.config.clone()).await.expect("b started");
    time::sleep(Duration::from_millis(300)).await;
    assert!(b_hub.linked().is_empty());
    drop(held);

    let (a_hub, _a_heard) = Hub::start(a_config).await.expect("a started");

    until("b dials a again", || {
        a_hub.linked().len() == 1 && b_hub.linked().len() == 1
    })
    .await;
}

#[test]
fn a_line_taken_out_of_the_hub_hangs_up_and_takes_no_more() {
    let (outbox, _outgoing) = wire::outbox();
    let linked = Linked {
        id: 1,
        dialed_by: [0; KEY],
        since: time::Instant::now(),
        device: String::from("노트북"),
        outbox: outbox.clone(),
    };

    drop(linked);

    assert!(!outbox.put(Arc::from(&b"{}"[..])));
}

async fn dial_naming_no_protocol(stream: TcpStream, from: &Pc, to: &Pc) {
    use tokio::io::AsyncReadExt;
    use tokio::io::AsyncWriteExt;
    let written = from.config.identity.written();
    let private_key = written
        .expose()
        .split_once(':')
        .and_then(|(private, _)| unhex(private))
        .expect("written key");
    let mut handshake = snow::Builder::new(wire::LINK.parse().expect("pattern"))
        .prologue(wire::PROLOGUE)
        .expect("prologue")
        .local_private_key(&private_key)
        .expect("key")
        .remote_public_key(&to.config.identity.public)
        .expect("their key")
        .build_initiator()
        .expect("initiator");
    let mut frame = vec![0u8; 65535];
    let length = handshake
        .write_message(br#"{"device":"b"}"#, &mut frame)
        .expect("said");
    let mut stream = stream;
    stream.write_all(b"L").await.expect("kind");
    stream
        .write_all(&u16::try_from(length).expect("short").to_be_bytes())
        .await
        .expect("length");
    stream.write_all(&frame[..length]).await.expect("frame");
    let mut answer = [0u8; 2];
    let _ = stream.read_exact(&mut answer).await;
}

#[tokio::test]
async fn a_pc_that_answers_a_pc_of_another_version_lists_it_as_such() {
    let a = pc("a", true);
    let b = pc("b", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let address = a_hub.listening().expect("listening").to_string();
    approve(a.config.keep.as_ref(), &b, None);

    let stream = TcpStream::connect(&address).await.expect("connected");
    dial_naming_no_protocol(stream, &b, &a).await;

    let b_key = hex(&b.config.identity.public);
    until("a lists b as another version", || {
        a.config
            .keep
            .seen()
            .peers
            .get(&b_key)
            .is_some_and(|peer| peer.state == LinkState::OtherVersion)
    })
    .await;
    assert!(a_hub.linked().is_empty());
}

async fn heard_kind(heard: &mut mpsc::UnboundedReceiver<Heard>, kind: &str) -> Heard {
    time::timeout(Duration::from_secs(10), async {
        loop {
            let heard = heard.recv().await.expect("still hearing");
            if heard.message["kind"] == kind {
                return heard;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{kind} heard in time"))
}

fn reaches(hub: &Hub, other: &Pc) -> bool {
    let key = hex(&other.config.identity.public);
    hub.linked().iter().any(|(linked, _)| *linked == key)
}

async fn chain(middle: &Pc, one: &Pc, two: &Pc) -> [(Arc<Hub>, mpsc::UnboundedReceiver<Heard>); 3] {
    let started = Hub::start(middle.config.clone()).await.expect("started");
    let address = started.0.listening().expect("listening").to_string();
    joined(middle, one, &address).await;
    joined(middle, two, &address).await;
    let one_started = Hub::start(one.config.clone()).await.expect("started");
    let two_started = Hub::start(two.config.clone()).await.expect("started");
    until("the two ends reach each other through the middle", || {
        reaches(&one_started.0, two) && reaches(&two_started.0, one)
    })
    .await;
    [started, one_started, two_started]
}

#[tokio::test]
async fn two_pcs_that_cannot_link_talk_through_one_that_links_both() {
    let (middle, one, two) = (pc("middle", true), pc("one", false), pc("two", false));
    let [
        (middle_hub, mut middle_heard),
        (one_hub, _one_heard),
        (_two_hub, mut two_heard),
    ] = chain(&middle, &one, &two).await;
    let one_key = hex(&one.config.identity.public);
    let two_key = hex(&two.config.identity.public);

    one_hub.broadcast(&json!({ "kind": "to everyone" }));
    let heard = heard_kind(&mut two_heard, "to everyone").await;
    assert_eq!(heard.public_key, one_key);
    assert_eq!(heard.device, "one");
    assert_eq!(
        heard_kind(&mut middle_heard, "to everyone")
            .await
            .public_key,
        one_key
    );

    assert!(one_hub.send(&two_key, json!({ "kind": "to two" })));
    assert_eq!(
        heard_kind(&mut two_heard, "to two").await.public_key,
        one_key
    );
    let middle_key = hex(&middle.config.identity.public);
    until("one keeps how it reaches each", || {
        let seen = one.config.keep.seen();
        let linked = |key: &str, via: Option<&String>| {
            seen.peers
                .get(key)
                .is_some_and(|peer| peer.state == LinkState::Linked && peer.via.as_ref() == via)
        };
        linked(&two_key, Some(&middle_key)) && linked(&middle_key, None)
    })
    .await;
    drop(middle_hub);
}

#[tokio::test]
async fn a_message_meant_for_one_pc_is_not_heard_by_the_pcs_that_pass_it_on() {
    let (middle, one, two) = (pc("middle", true), pc("one", false), pc("two", false));
    let [
        (_middle_hub, mut middle_heard),
        (one_hub, _one_heard),
        (_two_hub, mut two_heard),
    ] = chain(&middle, &one, &two).await;

    assert!(one_hub.send(
        &hex(&two.config.identity.public),
        json!({ "kind": "to two" })
    ));
    heard_kind(&mut two_heard, "to two").await;
    one_hub.broadcast(&json!({ "kind": "after" }));
    let next = heard_kind(&mut middle_heard, "after").await;

    assert_eq!(next.message["kind"], "after");
    while let Ok(heard) = middle_heard.try_recv() {
        assert_ne!(heard.message["kind"], "to two");
    }
}

#[derive(Debug, Default)]
struct Deaf {
    kept: KeptInMemory,
    deaf: std::sync::atomic::AtomicBool,
}

impl Keep for Deaf {
    fn book(&self) -> Result<Book, String> {
        self.kept.book()
    }

    fn edit_book(&self, edit: &mut dyn FnMut(&mut Book) -> bool) -> Result<Option<Book>, String> {
        if self.deaf.load(Ordering::SeqCst) {
            return Err(String::from("deaf"));
        }
        self.kept.edit_book(edit)
    }

    fn generation(&self) -> Result<Generation, String> {
        self.kept.generation()
    }

    fn adopt(&self, generation: &Generation) -> Result<(), String> {
        self.kept.adopt(generation)
    }

    fn invite(&self) -> Option<crate::peer::Invite> {
        self.kept.invite()
    }

    fn put_invite(&self, invite: &crate::peer::Invite) -> Result<(), String> {
        self.kept.put_invite(invite)
    }

    fn close_invite(&self) {
        self.kept.close_invite();
    }

    fn seen(&self) -> Seen {
        self.kept.seen()
    }

    fn keep_seen(&self, seen: &Seen) -> Result<(), String> {
        self.kept.keep_seen(seen)
    }
}

#[derive(Debug, Default)]
struct Slow {
    kept: KeptInMemory,
    slow: std::sync::atomic::AtomicBool,
    writing: std::sync::atomic::AtomicBool,
}

impl Slow {
    fn write(&self) {
        if self.slow.load(Ordering::SeqCst) {
            self.writing.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_secs(2));
            self.writing.store(false, Ordering::SeqCst);
        }
    }
}

impl Keep for Slow {
    fn book(&self) -> Result<Book, String> {
        self.kept.book()
    }

    fn edit_book(&self, edit: &mut dyn FnMut(&mut Book) -> bool) -> Result<Option<Book>, String> {
        self.write();
        self.kept.edit_book(edit)
    }

    fn generation(&self) -> Result<Generation, String> {
        self.kept.generation()
    }

    fn adopt(&self, generation: &Generation) -> Result<(), String> {
        self.kept.adopt(generation)
    }

    fn invite(&self) -> Option<crate::peer::Invite> {
        self.kept.invite()
    }

    fn put_invite(&self, invite: &crate::peer::Invite) -> Result<(), String> {
        self.kept.put_invite(invite)
    }

    fn close_invite(&self) {
        self.kept.close_invite();
    }

    fn seen(&self) -> Seen {
        self.kept.seen()
    }

    fn keep_seen(&self, seen: &Seen) -> Result<(), String> {
        self.write();
        self.kept.keep_seen(seen)
    }
}

#[tokio::test]
async fn what_the_pcs_say_goes_on_while_a_slow_disk_keeps_what_the_hub_learned() {
    let slow = Arc::new(Slow::default());
    let middle = Pc {
        config: HubConfig {
            keep: Arc::clone(&slow) as Arc<dyn Keep>,
            ..pc("middle", true).config
        },
    };
    let (one, two) = (pc("one", false), pc("two", false));
    let [
        (middle_hub, mut middle_heard),
        (one_hub, _one_heard),
        (_two_hub, _two_heard),
    ] = chain(&middle, &one, &two).await;
    let two_key = hex(&two.config.identity.public);
    slow.slow.store(true, Ordering::SeqCst);

    one.config
        .keep
        .edit_book(&mut |book| book.remove(&two_key))
        .expect("saved");
    until("the middle one starts to keep it", || {
        slow.writing.load(Ordering::SeqCst)
    })
    .await;
    one_hub.broadcast(&json!({ "kind": "meanwhile" }));
    heard_kind(&mut middle_heard, "meanwhile").await;

    assert_eq!(middle_hub.removed(), std::slice::from_ref(&two_key));
    assert!(
        slow.writing.load(Ordering::SeqCst),
        "nothing waited for the disk"
    );
    until("it is kept in the end", || {
        slow.kept.book().expect("book").removed.contains(&two_key)
    })
    .await;
}

#[tokio::test]
async fn what_the_disk_refused_is_not_forgotten_and_is_kept_once_it_takes_it() {
    let deaf = Arc::new(Deaf::default());
    let middle = Pc {
        config: HubConfig {
            keep: Arc::clone(&deaf) as Arc<dyn Keep>,
            ..pc("middle", true).config
        },
    };
    let (one, two) = (pc("one", false), pc("two", false));
    let [
        (middle_hub, _middle_heard),
        (_one_hub, _one_heard),
        (_two_hub, _two_heard),
    ] = chain(&middle, &one, &two).await;
    let two_key = hex(&two.config.identity.public);
    deaf.deaf.store(true, Ordering::SeqCst);

    one.config
        .keep
        .edit_book(&mut |book| book.remove(&two_key))
        .expect("saved");
    until("the middle one hears it", || {
        middle_hub.removed().contains(&two_key)
    })
    .await;
    assert!(!middle_hub.keep_learned().await);
    middle_hub.book();
    assert!(middle_hub.removed().contains(&two_key));

    deaf.deaf.store(false, Ordering::SeqCst);
    until("it is kept", || {
        deaf.kept.book().expect("book").removed.contains(&two_key)
    })
    .await;
}

#[tokio::test]
async fn a_pc_taken_away_gets_nothing_through_a_pc_that_has_not_heard_of_it() {
    let deaf = Arc::new(Deaf::default());
    let middle = Pc {
        config: HubConfig {
            keep: Arc::clone(&deaf) as Arc<dyn Keep>,
            ..pc("middle", true).config
        },
    };
    let (one, two) = (pc("one", false), pc("two", false));
    let [
        (_middle_hub, _middle_heard),
        (one_hub, _one_heard),
        (_two_hub, mut two_heard),
    ] = chain(&middle, &one, &two).await;
    let two_key = hex(&two.config.identity.public);
    deaf.deaf.store(true, Ordering::SeqCst);

    one.config
        .keep
        .edit_book(&mut |book| book.remove(&two_key))
        .expect("saved");
    until("one no longer reaches two", || !reaches(&one_hub, &two)).await;
    one_hub.broadcast(&json!({ "kind": "secret" }));
    assert!(!one_hub.send(&two_key, json!({ "kind": "secret" })));
    time::sleep(Duration::from_millis(500)).await;

    assert!(deaf.kept.book().expect("book").find(&two_key).is_some());
    while let Ok(heard) = two_heard.try_recv() {
        assert_ne!(heard.message["kind"], "secret");
    }
}

#[tokio::test]
async fn a_pc_reached_through_another_is_lost_when_the_pc_between_loses_it() {
    let (middle, one, two) = (pc("middle", true), pc("one", false), pc("two", false));
    let [
        (middle_hub, _middle_heard),
        (one_hub, _one_heard),
        (_two_hub, _two_heard),
    ] = chain(&middle, &one, &two).await;
    let two_key = hex(&two.config.identity.public);

    middle
        .config
        .keep
        .edit_book(&mut |book| book.remove(&two_key))
        .expect("saved");

    until("one no longer reaches two", || !reaches(&one_hub, &two)).await;
    assert!(!one_hub.send(&two_key, json!({ "kind": "lost" })));
    until("one keeps two as linked no more", || {
        one.config
            .keep
            .seen()
            .peers
            .get(&two_key)
            .is_none_or(|seen| seen.state == LinkState::Dropped)
    })
    .await;
    drop(middle_hub);
}

#[tokio::test]
async fn a_message_comes_once_when_two_ways_lead_to_a_pc() {
    let (middle, one, two) = (pc("middle", true), pc("one", true), pc("two", false));
    let [
        (_middle_hub, _middle_heard),
        (one_hub, _one_heard),
        (two_hub, mut two_heard),
    ] = chain(&middle, &one, &two).await;
    let one_address = one_hub.listening().expect("listening").to_string();
    approve(two.config.keep.as_ref(), &one, Some(one_address));
    approve(one.config.keep.as_ref(), &two, None);
    let one_key = hex(&one.config.identity.public);
    until("one and two link", || {
        two_hub.linked().iter().any(|(key, _)| *key == one_key)
            && two
                .config
                .keep
                .seen()
                .peers
                .get(&one_key)
                .is_some_and(|seen| seen.via.is_none())
    })
    .await;

    for n in 0..20 {
        one_hub.broadcast(&json!({ "kind": "counted", "n": n }));
    }
    let mut counted = Vec::new();
    while counted.len() < 20 {
        counted.push(heard_kind(&mut two_heard, "counted").await.message["n"].clone());
    }
    time::sleep(Duration::from_millis(500)).await;

    assert_eq!(counted, (0..20).map(|n| json!(n)).collect::<Vec<_>>());
    while let Ok(heard) = two_heard.try_recv() {
        assert_ne!(heard.message["kind"], "counted", "heard twice");
    }
}

#[tokio::test]
async fn an_offer_to_a_pc_reached_through_another_is_left_out_without_room_and_the_lines_stay() {
    let (middle, one, two) = (pc("middle", true), pc("one", false), pc("two", false));
    let [
        (middle_hub, _middle_heard),
        (one_hub, _one_heard),
        (_two_hub, mut two_heard),
    ] = chain(&middle, &one, &two).await;
    let two_key = hex(&two.config.identity.public);

    assert!(one_hub.offer(&two_key, &json!({ "kind": "roomy" }), usize::MAX));
    heard_kind(&mut two_heard, "roomy").await;
    assert!(!one_hub.offer(&two_key, &json!({ "kind": "cramped" }), 1));
    assert!(one_hub.send(&two_key, json!({ "kind": "after" })));
    heard_kind(&mut two_heard, "after").await;
    while let Ok(heard) = two_heard.try_recv() {
        assert_ne!(heard.message["kind"], "cramped");
    }

    assert!(reaches(&middle_hub, &two));
}

#[tokio::test]
async fn a_pc_reached_through_another_gets_a_new_number_when_it_comes_back_the_same_way() {
    let (middle, one, two) = (pc("middle", true), pc("one", false), pc("two", false));
    let [
        (_middle_hub, _middle_heard),
        (one_hub, _one_heard),
        (two_hub, _two_heard),
    ] = chain(&middle, &one, &two).await;
    let two_key = hex(&two.config.identity.public);
    let before = one_hub.line_of(&two_key).expect("reached");

    two_hub.hang_up_all();

    until("one reaches two again under a new number", || {
        one_hub
            .line_of(&two_key)
            .is_some_and(|number| number != before)
    })
    .await;
}

#[tokio::test]
async fn lines_that_end_together_leave_every_pc_with_the_lines_there_are() {
    let (middle, one, two) = (pc("middle", true), pc("one", false), pc("two", false));
    let [
        (middle_hub, _middle_heard),
        (one_hub, _one_heard),
        (two_hub, _two_heard),
    ] = chain(&middle, &one, &two).await;
    let middle_key = hex(&middle.config.identity.public);
    let told = |hub: &Hub| {
        hub.routes
            .lock()
            .expect("unpoisoned")
            .all()
            .into_iter()
            .find(|lines| lines.pc == middle_key)
            .map(|lines| lines.linked)
    };

    for _ in 0..3 {
        middle_hub.hang_up_all();
        until("the ends link to the middle again", || {
            middle_hub.lines.lock().expect("unpoisoned").len() == 2
        })
        .await;
    }

    let there: BTreeSet<String> = middle_hub
        .lines
        .lock()
        .expect("unpoisoned")
        .keys()
        .cloned()
        .collect();
    until("both ends know the middle's lines as they are", || {
        told(&one_hub).as_ref() == Some(&there) && told(&two_hub).as_ref() == Some(&there)
    })
    .await;
    assert!(reaches(&one_hub, &two) && reaches(&two_hub, &one));
}

async fn recorded_opening(from: &Pc, to: &Pc) -> Vec<u8> {
    use tokio::io::AsyncReadExt;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address");
    let recording = async {
        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut opening = vec![0u8; 3];
        stream
            .read_exact(&mut opening)
            .await
            .expect("kind and length");
        let length = usize::from(u16::from_be_bytes([opening[1], opening[2]]));
        let mut frame = vec![0u8; length];
        stream.read_exact(&mut frame).await.expect("first message");
        opening.extend_from_slice(&frame);
        opening
    };
    let dialing = async {
        let stream = TcpStream::connect(address).await.expect("connected");
        let _ = time::timeout(
            Duration::from_millis(500),
            wire::dial(
                stream,
                &from.config.identity,
                &to.config.identity.public,
                Start::Link,
                &hello(from),
            ),
        )
        .await;
    };
    tokio::join!(recording, dialing).0
}

#[tokio::test]
async fn an_opening_recorded_on_the_network_and_played_again_changes_nothing() {
    use tokio::io::AsyncWriteExt;

    let a = pc("a", true);
    let b = pc("b", false);
    let (a_hub, mut a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let address = a_hub.listening().expect("listening").to_string();
    joined(&a, &b, &address).await;
    let (_b_hub, _b_heard) = Hub::start(b.config.clone()).await.expect("b started");
    let b_key = hex(&b.config.identity.public);
    heard_kind(&mut a_heard, "linked").await;
    let line = a_hub.line_of(&b_key).expect("linked");
    let opening = recorded_opening(&b, &a).await;
    while a_heard.try_recv().is_ok() {}

    let mut replays = Vec::new();
    for _ in 0..3 {
        let mut replay = TcpStream::connect(&address).await.expect("connected");
        replay.write_all(&opening).await.expect("played");
        replays.push(replay);
    }
    time::sleep(Duration::from_millis(1500)).await;
    drop(replays);
    time::sleep(Duration::from_millis(300)).await;

    assert_eq!(a_hub.line_of(&b_key), Some(line));
    while let Ok(heard) = a_heard.try_recv() {
        assert_ne!(heard.message["kind"], "linked");
    }
}

#[tokio::test]
async fn a_connection_that_only_says_it_joins_does_not_hold_up_a_join() {
    use tokio::io::AsyncWriteExt;

    let a = pc("a", true);
    let b = pc("b", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let address = a_hub.listening().expect("listening").to_string();
    let mut silent = TcpStream::connect(&address).await.expect("connected");
    silent.write_all(b"J").await.expect("said");
    time::sleep(Duration::from_millis(200)).await;

    joined(&a, &b, &address).await;
    drop(silent);
}

#[tokio::test]
async fn a_pc_reached_through_another_is_not_reached_directly() {
    let (middle, one, two) = (pc("middle", true), pc("one", false), pc("two", false));
    let [
        (middle_hub, _middle_heard),
        (one_hub, _one_heard),
        (_two_hub, _two_heard),
    ] = chain(&middle, &one, &two).await;
    let (middle_key, two_key) = (
        hex(&middle.config.identity.public),
        hex(&two.config.identity.public),
    );

    assert!(one_hub.reached_directly(&middle_key));
    assert!(!one_hub.reached_directly(&two_key));
    assert!(middle_hub.reached_directly(&two_key));
    assert!(!one_hub.reached_directly("nobody"));
}

async fn line_from(other: &Pc, to: &Pc) -> (wire::Line, wire::Line) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address");
    let answering = async {
        let (stream, _) = listener.accept().await.expect("accepted");
        wire::answer(
            stream,
            &to.config.identity,
            |_, _| wire::Admit::Yes,
            || None,
            &hello(to),
        )
        .await
        .map(|(line, _)| line)
        .map_err(|_| "refused")
        .expect("answered")
    };
    let dialing = async {
        let stream = TcpStream::connect(address).await.expect("connected");
        wire::dial(
            stream,
            &other.config.identity,
            &to.config.identity.public,
            Start::Link,
            &hello(other),
        )
        .await
        .map_err(|_| "refused")
        .expect("dialed")
    };
    tokio::join!(answering, dialing)
}

#[tokio::test]
async fn a_new_line_from_a_pc_whose_old_line_is_long_held_takes_its_place() {
    let (one, two) = (pc("one", false), pc("two", false));
    let (here, there) = if one.config.identity.public < two.config.identity.public {
        (one, two)
    } else {
        (two, one)
    };
    approve(here.config.keep.as_ref(), &there, None);
    let (ours, theirs) = (here.config.identity.public, there.config.identity.public);
    let key = hex(&theirs);
    let (hub, _heard) = Hub::start(here.config.clone()).await.expect("started");
    let dialed_by = |hub: &Hub| {
        hub.lines
            .lock()
            .expect("unpoisoned")
            .get(&key)
            .map(|line| line.dialed_by)
    };

    let (first, _first_end) = line_from(&there, &here).await;
    tokio::spawn(Arc::clone(&hub).take(first, ours));
    until("the first line is held", || dialed_by(&hub) == Some(ours)).await;
    let (same_moment, _same_moment_end) = line_from(&there, &here).await;
    Arc::clone(&hub).take(same_moment, theirs).await;
    assert_eq!(
        dialed_by(&hub),
        Some(ours),
        "of two lines dialed at once, the one both PCs prefer stays"
    );

    time::pause();
    time::advance(SAME_MOMENT + Duration::from_secs(1)).await;
    time::resume();
    let (later, _later_end) = line_from(&there, &here).await;
    tokio::spawn(Arc::clone(&hub).take(later, theirs));

    until("the later line is held", || dialed_by(&hub) == Some(theirs)).await;
}

#[tokio::test]
async fn a_hub_started_with_a_prebound_listener_accepts_peers_on_that_socket() {
    let a = pc("a", false);
    let b = pc("b", false);
    let listener = Hub::bind("127.0.0.1:0".parse().expect("address"))
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address");
    let (a_hub, _a_heard) =
        Hub::start_with_listener(a.config.clone(), Door::default(), Some(listener))
            .expect("a started");
    assert_eq!(a_hub.listening(), Some(address));

    let secret = a.config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: a.config.identity.public,
        secret,
        addresses: Vec::new(),
    };
    let joined = join(
        &b.config.identity,
        &hello(&b),
        &code,
        &[address.to_string()],
        b.config.keep.as_ref(),
    )
    .await
    .expect("joined");
    assert_eq!(joined.device, "a");
}

async fn freezing_proxy(to: String, frozen: watch::Receiver<bool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(async move {
        while let Ok((mut from, _)) = listener.accept().await {
            if *frozen.borrow() {
                continue;
            }
            let mut there = TcpStream::connect(&to).await.expect("connected");
            let mut frozen = frozen.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut from, &mut there) => return,
                    _ = frozen.wait_for(|frozen| *frozen) => {}
                }
                std::future::pending::<()>().await;
            });
        }
    });
    address
}

#[tokio::test]
async fn an_answer_reaches_a_pc_that_lost_the_line_this_pc_still_holds() {
    let (middle, one, two) = (pc("middle", true), pc("one", true), pc("two", false));
    let [
        (_middle_hub, _middle_heard),
        (one_hub, mut one_heard),
        (two_hub, mut two_heard),
    ] = chain(&middle, &one, &two).await;
    let one_key = hex(&one.config.identity.public);
    let two_key = hex(&two.config.identity.public);
    let (freeze, frozen) = watch::channel(false);
    let one_address = one_hub.listening().expect("listening").to_string();
    let proxied = freezing_proxy(one_address, frozen).await;
    approve(one.config.keep.as_ref(), &two, None);
    approve(two.config.keep.as_ref(), &one, Some(proxied));
    until("one and two link", || {
        one_hub.reached_directly(&two_key) && two_hub.reached_directly(&one_key)
    })
    .await;

    freeze.send_replace(true);
    one_hub.lines.lock().expect("unpoisoned").remove(&two_key);
    one_hub.lines_changed();
    until("one reaches two through the middle", || {
        reaches(&one_hub, &two) && !one_hub.reached_directly(&two_key)
    })
    .await;
    assert!(one_hub.send(&two_key, json!({ "kind": "asked" })));
    heard_kind(&mut two_heard, "asked").await;
    assert!(two_hub.send(&one_key, json!({ "kind": "answered" })));

    let answered = heard_kind(&mut one_heard, "answered").await;

    assert_eq!(answered.public_key, two_key);
}

fn restored(count: u64) -> Generation {
    Generation {
        count,
        at_ms: 1_700_000_000_000,
        id: String::from("one"),
    }
}

async fn linked_by_hand(
    listening: &Pc,
    dialing: &Pc,
) -> [(Arc<Hub>, mpsc::UnboundedReceiver<Heard>); 2] {
    let first = Hub::start(listening.config.clone()).await.expect("started");
    let peer = |pc: &Pc, address: Option<String>| Peer {
        device: pc.config.device.clone(),
        name: pc.config.name.clone(),
        public_key: hex(&pc.config.identity.public),
        address,
        since: now(),
        heard: now(),
        window: false,
    };
    let address = first.0.listening().expect("listening").to_string();
    listening
        .config
        .keep
        .edit_book(&mut |book| book.approve(peer(dialing, None)))
        .expect("kept");
    dialing
        .config
        .keep
        .edit_book(&mut |book| book.approve(peer(listening, Some(address.clone()))))
        .expect("kept");
    let second = Hub::start(dialing.config.clone()).await.expect("started");
    [first, second]
}

#[tokio::test]
async fn a_pc_of_an_earlier_generation_learns_of_the_later_one_and_links_with_no_pc_of_it() {
    for earlier_listens in [true, false] {
        let (a, b) = (pc("a", true), pc("b", false));
        let (earlier, later) = if earlier_listens { (&a, &b) } else { (&b, &a) };
        later.config.keep.adopt(&restored(2)).expect("kept");
        earlier.config.keep.adopt(&restored(1)).expect("kept");
        let hubs = linked_by_hand(&a, &b).await;
        let [(a_hub, _a_heard), (b_hub, _b_heard)] = &hubs;
        let (earlier_hub, later_hub) = if earlier_listens {
            (a_hub, b_hub)
        } else {
            (b_hub, a_hub)
        };

        let told = time::timeout(Duration::from_secs(10), earlier_hub.behind())
            .await
            .expect("told in time");

        assert_eq!(told, restored(2));
        assert!(
            time::timeout(Duration::from_millis(300), later_hub.behind())
                .await
                .is_err(),
            "the later one is behind nobody"
        );
        assert!(a_hub.linked().is_empty() && b_hub.linked().is_empty());
    }
}

#[tokio::test]
async fn pcs_of_one_generation_link() {
    let (a, b) = (pc("a", true), pc("b", false));
    for pc in [&a, &b] {
        pc.config.keep.adopt(&restored(3)).expect("kept");
    }
    let [(a_hub, _a_heard), (b_hub, _b_heard)] = linked_by_hand(&a, &b).await;
    until("the two link", || {
        a_hub.linked().len() == 1 && b_hub.linked().len() == 1
    })
    .await;
}

#[tokio::test]
async fn a_dotori_from_before_generations_links_until_a_backup_is_restored() {
    let a = pc("a", true);
    let b = pc("b", false);
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    let b_key = hex(&b.config.identity.public);
    let hello = hello(&b);
    assert_eq!(hello.generation, None);
    assert!(a_hub.shares_data_with(&b_key, &hello));

    a.config.keep.adopt(&restored(1)).expect("kept");
    a_hub.book();

    assert!(!a_hub.shares_data_with(&b_key, &hello));
}

#[tokio::test]
async fn a_new_pc_that_joins_counts_its_data_as_the_pc_it_joined_does() {
    let (a, b) = (pc("a", true), pc("b", false));
    a.config.keep.adopt(&restored(4)).expect("kept");
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    join_with_code(&a, &a_hub, &b).await;

    assert_eq!(b.config.keep.generation(), Ok(restored(4)));
    let (b_hub, _b_heard) = Hub::start(b.config.clone()).await.expect("b started");
    until("the two link", || {
        a_hub.linked().len() == 1 && b_hub.linked().len() == 1
    })
    .await;
}

#[tokio::test]
async fn a_pc_that_takes_in_one_of_a_later_generation_keeps_its_own_and_is_behind() {
    let (a, b) = (pc("a", true), pc("b", false));
    a.config.keep.adopt(&restored(1)).expect("kept");
    b.config.keep.adopt(&restored(4)).expect("kept");
    let (a_hub, _a_heard) = Hub::start(a.config.clone()).await.expect("a started");
    join_with_code(&a, &a_hub, &b).await;
    let (_b_hub, _b_heard) = Hub::start(b.config.clone()).await.expect("b started");

    let told = time::timeout(Duration::from_secs(10), a_hub.behind())
        .await
        .expect("told in time");

    assert_eq!(told, restored(4));
    assert_eq!(a.config.keep.generation(), Ok(restored(1)));
}

async fn join_with_code(inviting: &Pc, hub: &Hub, joining: &Pc) {
    let code = Code {
        public_key: inviting.config.identity.public,
        secret: inviting
            .config
            .keep
            .open_invite(now() + 600)
            .expect("invite"),
        addresses: Vec::new(),
    };
    let address = hub.listening().expect("listening").to_string();
    join(
        &joining.config.identity,
        &hello(joining),
        &code,
        &[address],
        joining.config.keep.as_ref(),
    )
    .await
    .expect("joined");
    until("the inviting PC approves it", || {
        approved(
            inviting.config.keep.as_ref(),
            &joining.config.identity.public,
        )
    })
    .await;
}

#[test]
fn a_later_restore_orders_after_an_earlier_one() {
    let one = restored(1);
    let later = Generation {
        at_ms: one.at_ms + 1,
        ..one.clone()
    };
    let other = Generation {
        id: String::from("two"),
        ..one.clone()
    };
    assert!(Generation::default() < one && one < later && one < other && later < restored(2));
}
