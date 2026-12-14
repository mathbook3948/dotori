use super::*;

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
    let seen = b.config.keep.seen();
    assert_eq!(
        seen.peers[&hex(&a.config.identity.public)].state,
        LinkState::Linked
    );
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
        .edit_book(&mut |book| book.remove(&hex(&b.config.identity.public), now() + 1))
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
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bound")
        .local_addr()
        .expect("address")
        .port();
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
        device: String::from("노트북"),
        outbox: outbox.clone(),
    };

    drop(linked);

    assert!(!outbox.put(Arc::from(&b"{}"[..])));
}

async fn dial_naming_no_protocol(stream: TcpStream, from: &Pc, to: &Pc) {
    use tokio::io::AsyncReadExt;
    use tokio::io::AsyncWriteExt;
    let mut handshake = snow::Builder::new(wire::LINK.parse().expect("pattern"))
        .prologue(wire::PROLOGUE)
        .expect("prologue")
        .local_private_key(from.config.identity.private_key())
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
