use tokio::net::TcpListener;

use super::*;

async fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address");
    let (dialed, answered) = tokio::join!(TcpStream::connect(address), listener.accept());
    (dialed.expect("dialed"), answered.expect("answered").0)
}

fn hello(device: &str) -> Hello {
    Hello {
        device: device.to_owned(),
        name: device.to_uppercase(),
        address: None,
        window: false,
        generation: None,
    }
}

#[tokio::test]
async fn approved_pcs_link_and_carry_messages_longer_than_a_frame() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let ha = hello("a");
    let hb = hello("b");
    let (dialed, answered) = pair().await;
    let b_key = b.public;
    let a_key = a.public;

    let (dial, answer) = tokio::join!(
        dial(dialed, &a, &b_key, Start::Link, &ha),
        answer(answered, &b, |key, _| only(*key == a_key), || None, &hb),
    );
    let dial = dial.expect("dialed");
    let (answer, start) = answer.expect("answered");

    assert_eq!(start, Start::Link);
    assert_eq!(dial.hello.device, "b");
    assert_eq!(answer.hello.device, "a");
    assert_eq!(answer.public_key, a_key);
    let (a_send, a_sent) = outbox();
    let (a_heard, _a_hearing) = mpsc::unbounded_channel();
    let (_b_send, b_sent) = outbox();
    let (b_heard, mut b_hearing) = mpsc::unbounded_channel();
    tokio::spawn(dial.carry(a_sent, a_heard));
    tokio::spawn(answer.carry(b_sent, b_heard));
    let long = "도토리".repeat(60_000);
    assert!(
        a_send.put(encode(&serde_json::json!({ "kind": "note", "text": long })).expect("encoded"))
    );
    let heard = b_hearing.recv().await.expect("heard");
    assert_eq!(heard["text"].as_str().map(str::len), Some(long.len()));
}

#[tokio::test]
async fn two_pcs_that_send_each_other_long_messages_at_once_both_hear_them() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let (dialed, answered) = pair().await;
    let (a_key, b_key) = (a.public, b.public);
    let (ha, hb) = (hello("a"), hello("b"));
    let (dial, answer) = tokio::join!(
        dial(dialed, &a, &b_key, Start::Link, &ha),
        answer(answered, &b, |key, _| only(*key == a_key), || None, &hb),
    );
    let (a_send, a_sent) = outbox();
    let (a_heard, mut a_hearing) = mpsc::unbounded_channel();
    let (b_send, b_sent) = outbox();
    let (b_heard, mut b_hearing) = mpsc::unbounded_channel();
    tokio::spawn(dial.expect("dialed").carry(a_sent, a_heard));
    tokio::spawn(answer.expect("answered").0.carry(b_sent, b_heard));
    let long = "x".repeat(24 * 1024 * 1024);
    let message = encode(&serde_json::json!({ "kind": "note", "text": long })).expect("encoded");

    assert!(a_send.put(message.clone()));
    assert!(b_send.put(message));

    let both = async { tokio::join!(a_hearing.recv(), b_hearing.recv()) };
    let (by_a, by_b) = time::timeout(Duration::from_secs(30), both)
        .await
        .expect("each PC went on reading while it sent");
    for heard in [by_a, by_b] {
        let heard = heard.expect("heard");
        assert_eq!(heard["text"].as_str().map(str::len), Some(long.len()));
    }
}

#[tokio::test]
async fn neither_pc_holds_a_short_message_back_to_send_it_with_the_next() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let (ha, hb) = (hello("a"), hello("b"));
    let (dialed, answered) = pair().await;
    let watched = [&dialed, &answered]
        .map(|stream| socket2::SockRef::from(stream).try_clone().expect("cloned"));
    let (b_key, a_key) = (b.public, a.public);

    let (dial, answer) = tokio::join!(
        dial(dialed, &a, &b_key, Start::Link, &ha),
        answer(answered, &b, |key, _| only(*key == a_key), || None, &hb),
    );
    dial.expect("dialed");
    answer.expect("answered");

    for socket in watched {
        assert!(socket.tcp_nodelay().expect("read"));
    }
}

fn only(admitted: bool) -> Admit {
    if admitted { Admit::Yes } else { Admit::No }
}

#[tokio::test]
async fn a_device_the_owner_took_away_is_told_so_and_another_is_told_nothing() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let (ha, hb) = (hello("a"), hello("b"));
    for (admit, removed) in [(Admit::Removed, true), (Admit::No, false)] {
        let (dialed, answered) = pair().await;
        let (dial, answer) = tokio::join!(
            dial(dialed, &a, &b.public, Start::Link, &ha),
            answer(answered, &b, |_, _| admit, || None, &hb),
        );
        assert_eq!(dial.expect_err("refused") == Refused::Removed, removed);
        assert!(answer.is_err());
    }
}

#[tokio::test]
async fn a_pc_the_owner_has_not_approved_is_refused() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let ha = hello("a");
    let hb = hello("b");
    let (dialed, answered) = pair().await;
    let b_key = b.public;

    let (_, answer) = tokio::join!(
        dial(dialed, &a, &b_key, Start::Link, &ha),
        answer(answered, &b, |_, _| Admit::No, || None, &hb),
    );

    assert!(
        answer
            .expect_err("refused")
            .to_string()
            .contains("not approved")
    );
}

#[tokio::test]
async fn a_dialer_that_has_the_wrong_key_for_the_other_pc_fails() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let ha = hello("a");
    let hb = hello("b");
    let wrong = Identity::generate().expect("wrong").public;
    let (dialed, answered) = pair().await;

    let (dial, answer) = tokio::join!(
        dial(dialed, &a, &wrong, Start::Link, &ha),
        answer(answered, &b, |_, _| Admit::Yes, || None, &hb),
    );

    assert!(dial.is_err());
    assert!(answer.is_err());
}

fn joining(_: &[u8; KEY], start: &Start) -> Admit {
    only(matches!(start, Start::Join(_)))
}

#[tokio::test]
async fn joining_needs_the_invites_secret() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let ha = hello("a");
    let hb = hello("b");
    let b_key = b.public;
    let secret = Secret::new([3u8; SECRET]);

    let (dialed, answered) = pair().await;
    let (dial_ok, answer_ok) =
        tokio::join!(dial(dialed, &a, &b_key, Start::Join(secret), &ha), async {
            answer(answered, &b, joining, || Some(secret), &hb)
                .await
                .map(|(_, start)| start)
        },);
    assert!(dial_ok.is_ok());
    assert_eq!(answer_ok.expect("joined"), Start::Join(secret));

    let (dialed, answered) = pair().await;
    let (_, answer_wrong) = tokio::join!(
        dial(
            dialed,
            &a,
            &b_key,
            Start::Join(Secret::new([4u8; SECRET])),
            &ha
        ),
        answer(answered, &b, joining, || Some(secret), &hb),
    );
    assert!(
        answer_wrong
            .expect_err("refused")
            .to_string()
            .contains("handshake")
    );

    let (dialed, answered) = pair().await;
    let (_, answer_none) = tokio::join!(
        dial(dialed, &a, &b_key, Start::Join(secret), &ha),
        answer(answered, &b, |_, _| Admit::No, || None, &hb),
    );
    assert!(
        answer_none
            .expect_err("no invite")
            .to_string()
            .contains("no invite")
    );
}

#[test]
fn an_outbox_nobody_empties_takes_no_more_than_its_bytes_and_then_refuses_everything() {
    let (outbox, _outgoing) = outbox();
    let mebibyte: Arc<[u8]> = vec![b'1'; 1024 * 1024].into();
    let fits = QUEUE_BYTES / mebibyte.len();

    for _ in 0..fits {
        assert!(outbox.put(Arc::clone(&mebibyte)));
    }

    assert!(!outbox.put(Arc::clone(&mebibyte)));
    assert!(!outbox.put(Arc::from(&b"1"[..])));
}

#[test]
fn an_offer_past_its_room_is_left_out_and_the_line_stays_up() {
    let (outbox, _outgoing) = outbox();
    let kibibyte: Arc<[u8]> = vec![b'1'; 1024].into();

    assert!(outbox.offer(Arc::clone(&kibibyte), 2048));
    assert!(outbox.offer(Arc::clone(&kibibyte), 2048));
    assert!(!outbox.offer(Arc::clone(&kibibyte), 2048));

    assert!(outbox.put(kibibyte));
}

#[test]
fn an_outbox_nobody_empties_takes_no_more_than_its_count() {
    let (outbox, _outgoing) = outbox();
    let small: Arc<[u8]> = Arc::from(&b"1"[..]);

    for _ in 0..QUEUE_COUNT {
        assert!(outbox.put(Arc::clone(&small)));
    }

    assert!(!outbox.put(small));
}

#[test]
fn a_message_longer_than_a_line_carries_is_not_encoded() {
    let long = "1".repeat(MESSAGE_LONGEST);

    assert!(encode(&serde_json::json!(long)).is_err());
    assert!(encode(&serde_json::json!({ "kind": "note" })).is_ok());
}

async fn answer_as_another_version(stream: TcpStream, identity: &Identity, protocol: u32) {
    let Ends {
        mut read,
        mut write,
    } = stream.into();
    let mut kind = [0u8];
    read.read_exact(&mut kind).await.expect("kind");
    let mut handshake = builder(Start::Link, identity, None)
        .expect("builder")
        .build_responder()
        .expect("responder");
    read_handshake(&mut handshake, &mut read)
        .await
        .expect("heard");
    let said = serde_json::json!({ "protocol": protocol, "device": "b", "shape": "new" });
    send_handshake(
        &mut handshake,
        &mut write,
        &serde_json::to_vec(&said).expect("json"),
    )
    .await
    .expect("said");
}

async fn dial_as_another_version(stream: TcpStream, identity: &Identity, key: &[u8; KEY]) -> Hello {
    let Ends {
        mut read,
        mut write,
    } = stream.into();
    let mut handshake = builder(Start::Link, identity, None)
        .expect("builder")
        .remote_public_key(key)
        .expect("key")
        .build_initiator()
        .expect("initiator");
    write.write_all(b"L").await.expect("kind");
    send_handshake(&mut handshake, &mut write, br#"{"device":"a"}"#)
        .await
        .expect("said");
    let heard = read_handshake(&mut handshake, &mut read)
        .await
        .expect("heard");
    serde_json::from_slice(&heard).expect("a hello")
}

#[tokio::test]
async fn a_pc_of_another_protocol_is_refused_by_the_pc_that_dials_it() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let ha = hello("a");
    let (dialed, answered) = pair().await;

    let (dial, ()) = tokio::join!(
        dial(dialed, &a, &b.public, Start::Link, &ha),
        answer_as_another_version(answered, &b, PROTOCOL + 1),
    );

    assert_eq!(
        dial.expect_err("refused"),
        Refused::OtherVersion {
            public_key: b.public,
            theirs: Some(PROTOCOL + 1)
        }
    );
}

#[tokio::test]
async fn a_pc_that_names_no_protocol_is_refused_but_still_hears_this_pcs_hello() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let a_key = a.public;
    let hb = hello("b");
    let (dialed, answered) = pair().await;

    let (heard, answer) = tokio::join!(
        dial_as_another_version(dialed, &a, &b.public),
        answer(answered, &b, |key, _| only(*key == a_key), || None, &hb),
    );

    assert_eq!(
        answer.expect_err("refused"),
        Refused::OtherVersion {
            public_key: a_key,
            theirs: None
        }
    );
    assert_eq!(
        heard.device, "b",
        "the dialer learns who answered and can say why"
    );
}

async fn recorded_opening(identity: &Identity, key: &[u8; KEY], start: Start) -> Vec<u8> {
    let (dialed, answered) = pair().await;
    let (mut read, _write) = answered.into_split();
    let recording = async {
        let mut opening = vec![0u8; 3];
        read.read_exact(&mut opening)
            .await
            .expect("kind and length");
        let length = usize::from(u16::from_be_bytes([opening[1], opening[2]]));
        let mut frame = vec![0u8; length];
        read.read_exact(&mut frame).await.expect("first message");
        opening.extend_from_slice(&frame);
        opening
    };
    let ha = hello("a");
    let (_, opening) = tokio::join!(
        time::timeout(
            Duration::from_millis(500),
            dial(dialed, identity, key, start, &ha)
        ),
        recording
    );
    opening
}

#[tokio::test]
async fn an_opening_recorded_and_played_again_opens_no_line() {
    let a = Identity::generate().expect("a");
    let b = Identity::generate().expect("b");
    let a_key = a.public;
    let opening = recorded_opening(&a, &b.public, Start::Link).await;

    let (mut replayed, answered) = pair().await;
    replayed.write_all(&opening).await.expect("played");
    let hb = hello("b");
    let (answer, ()) = tokio::join!(
        answer(answered, &b, |key, _| only(*key == a_key), || None, &hb),
        async {
            let mut reply = vec![0u8; 512];
            let _ = time::timeout(Duration::from_secs(1), replayed.read(&mut reply)).await;
            drop(replayed);
        },
    );

    assert!(answer.is_err());
}

#[tokio::test]
async fn a_pc_that_says_nothing_is_dropped_before_the_handshake_wait() {
    let b = Identity::generate().expect("b");
    let (_silent, answered) = pair().await;
    let began = time::Instant::now();

    let answer = answer(answered, &b, |_, _| Admit::Yes, || None, &hello("b")).await;

    assert!(answer.is_err());
    assert!(began.elapsed() < HANDSHAKE_WAIT);
}
