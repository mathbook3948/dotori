use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::time;

use super::*;

const WAIT: Duration = Duration::from_secs(10);

async fn admitted(name: Name) -> (Door, Proven) {
    let (door, doorway) = open(name).expect("opened");
    (door, doorway.admit().expect("admitting"))
}

#[tokio::test]
async fn both_ends_that_know_the_secret_talk_after_the_opening() {
    let (door, mut proven) = admitted(Name::Daemon).await;

    let mut dialed = door.dial().await.expect("dialed");
    dialed.write_all(b"hello\n").await.expect("sent");
    let mut answered = time::timeout(WAIT, proven.next())
        .await
        .expect("in time")
        .expect("a proven connection");
    let mut heard = [0u8; 6];
    answered.read_exact(&mut heard).await.expect("read");

    assert_eq!(&heard, b"hello\n");
}

#[tokio::test]
async fn neither_end_holds_a_short_message_back_to_send_it_with_the_next() {
    let (door, mut proven) = admitted(Name::Daemon).await;

    let dialed = door.dial().await.expect("dialed");
    let answered = time::timeout(WAIT, proven.next())
        .await
        .expect("in time")
        .expect("a proven connection");

    assert!(dialed.nodelay().expect("read"));
    assert!(answered.nodelay().expect("read"));
}

#[tokio::test]
async fn a_process_on_a_stale_doors_port_gets_only_a_nonce_and_the_dialer_refuses_it() {
    let (door, doorway) = open(Name::Daemon).expect("opened");
    drop(doorway);
    let squatter = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
    let stale = Door {
        port: squatter.local_addr().expect("address").port(),
        ..door.clone()
    };
    let heard = tokio::spawn(async move {
        let (mut stream, _) = squatter.accept().await.expect("accepted");
        stream.write_all(&[7u8; 64]).await.expect("answered");
        let mut heard = Vec::new();
        let _ = time::timeout(Duration::from_secs(1), stream.read_to_end(&mut heard)).await;
        heard
    });

    let dialed = stale.dial().await;
    let heard = heard.await.expect("squatter ran");

    assert_eq!(
        dialed.expect_err("refused").kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert_eq!(heard.len(), 32, "the squatter heard only the nonce");
    assert!(!heard.windows(16).any(|part| {
        door.secret
            .expose()
            .as_bytes()
            .windows(16)
            .any(|secret| secret == part)
    }));
}

#[tokio::test]
async fn a_dialer_without_the_secret_is_never_admitted() {
    let (door, mut proven) = admitted(Name::Daemon).await;
    let guess = Door {
        secret: Secret::from("not the secret"),
        ..door.clone()
    };

    let mut dialed = guess.dial().await;
    if let Ok(stream) = &mut dialed {
        let _ = stream.write_all(b"{\"kind\":\"say\"}\n").await;
    }

    assert!(dialed.is_err(), "the answer does not prove a wrong secret");
    assert!(
        time::timeout(Duration::from_secs(3), proven.next())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_proof_for_one_door_does_not_open_another_with_the_same_secret() {
    let (door, mut proven) = admitted(Name::Screen).await;
    let other = Door {
        name: Name::Daemon,
        ..door
    };

    assert_eq!(
        other.dial().await.expect_err("refused").kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert!(
        time::timeout(Duration::from_secs(3), proven.next())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn silent_dialers_never_keep_a_proving_one_out() {
    let (door, mut proven) = admitted(Name::Daemon).await;
    let mut silent = Vec::new();
    for _ in 0..UNPROVEN * 8 {
        silent.push(
            TcpStream::connect(("127.0.0.1", door.port))
                .await
                .expect("connected"),
        );
    }

    let started = time::Instant::now();
    let dialed = door.dial().await;
    let answered = time::timeout(WAIT, proven.next()).await.expect("in time");

    assert!(started.elapsed() < PROVE_WAIT, "{:?}", started.elapsed());

    assert!(dialed.is_ok());
    assert!(answered.is_some());
}

#[tokio::test]
async fn silent_dialers_never_push_out_one_that_proved_itself_and_waits_to_be_taken() {
    let (door, mut proven) = admitted(Name::Daemon).await;
    let mut proved = Vec::new();
    for _ in 0..3 {
        proved.push(door.dial().await.expect("dialed"));
    }
    let mut silent = Vec::new();
    for _ in 0..UNPROVEN * 2 {
        silent.push(
            TcpStream::connect(("127.0.0.1", door.port))
                .await
                .expect("connected"),
        );
    }
    let last = door.dial().await.expect("dialed");

    for _ in 0..4 {
        let mut answered = time::timeout(WAIT, proven.next())
            .await
            .expect("in time")
            .expect("a proven connection");
        answered.write_all(b"in\n").await.expect("sent");
    }
    for mut dialed in proved.into_iter().chain([last]) {
        let mut heard = [0u8; 3];
        time::timeout(WAIT, dialed.read_exact(&mut heard))
            .await
            .expect("in time")
            .expect("still open");
        assert_eq!(&heard, b"in\n");
    }
}

#[tokio::test]
async fn a_line_longer_than_allowed_is_refused_and_shorter_ones_come_whole() {
    let (mut write, read) = tokio::io::duplex(1024);
    let mut lines = Lines::new(read, 8);
    write.write_all(b"short\n123456789\n").await.expect("sent");

    assert_eq!(
        lines.next().await.expect("read"),
        Some(String::from("short"))
    );
    assert_eq!(
        lines.next().await.expect_err("too long").kind(),
        std::io::ErrorKind::InvalidData
    );
}
