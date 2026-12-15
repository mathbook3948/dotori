use std::sync::Arc;

use dotori_connectors::channel::app::AppChannel;
use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::message::Incoming;
use dotori_secret::Secret;

use super::*;
use crate::door::Door;

#[test]
fn starts_dotori_once_when_it_was_never_seen() {
    let (first, daemon) = step(Daemon::Unseen, true);
    assert_eq!(first, Step::Start);
    let (second, _) = step(daemon, true);
    assert_eq!(second, Step::Starting);
}

#[test]
fn never_starts_dotori_after_seeing_the_lock_held() {
    let (next, daemon) = step(Daemon::Seen, true);
    assert_eq!(next, Step::Gone);
    assert_eq!(daemon, Daemon::Seen);
}

#[test]
fn closes_when_dotori_stops_after_the_window_connected() {
    assert_eq!(step(Daemon::Reached, true).0, Step::Gone);
}

#[test]
fn a_held_lock_shows_the_link_failure_and_keeps_the_state() {
    for daemon in [
        Daemon::Unseen,
        Daemon::Started { free: 3 },
        Daemon::Seen,
        Daemon::Reached,
    ] {
        assert_eq!(step(daemon, false), (Step::Show, daemon));
    }
}

#[test]
fn gives_up_waiting_after_the_patience_runs_out() {
    let (_, mut daemon) = step(Daemon::Unseen, true);
    for _ in 1..START_RETRIES {
        let (next, after) = step(daemon, true);
        assert_eq!(next, Step::Starting);
        daemon = after;
    }
    assert_eq!(step(daemon, true).0, Step::CouldNotStart);
}

struct Running {
    home: Home,
    _lock: Exclusive,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home.root);
    }
}

fn running(name: &str, port: u16) -> Running {
    let root = std::env::temp_dir().join(format!("dotori-link-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("made");
    let home = Home { root };
    let lock = Exclusive::take(&home.lock()).expect("locked");
    PcStore::new(&home)
        .open_door(
            door::DAEMON,
            &Door {
                port,
                token: Secret::from("secret"),
            },
        )
        .expect("written");
    Running { home, _lock: lock }
}

async fn reach(home: &Home, build: &str) -> (Result<Ended, String>, Vec<Update>) {
    let (updates, mut heard) = mpsc::unbounded_channel();
    let (_say, mut said) = mpsc::unbounded_channel();
    let mut daemon = Daemon::Seen;
    let ended = session(home, build, &updates, &mut said, &mut daemon).await;
    let mut got = Vec::new();
    while let Ok(update) = heard.try_recv() {
        got.push(update);
    }
    (ended, got)
}

#[tokio::test]
async fn a_daemon_of_another_build_keeps_the_window_down_and_says_why() {
    let (channel, address) = AppChannel::bind(Secret::new(String::from("secret"))).expect("bound");
    let running = running("other-build", address.port());
    tokio::spawn(async move {
        let _ = channel.run(Arc::new(Nobody)).await;
    });

    let (ended, got) = reach(&running.home, "another").await;

    assert_eq!(ended.err().as_deref(), Some(OTHER_BUILD));
    assert!(got.is_empty(), "{got:?}");
}

#[tokio::test]
async fn a_daemon_that_does_not_welcome_the_window_is_another_build() {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bound");
    let running = running("no-welcome", listener.local_addr().expect("address").port());
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut hello = String::new();
        let (read, mut write) = stream.split();
        BufReader::new(read)
            .read_line(&mut hello)
            .await
            .expect("read");
        let line = serde_json::to_string(&ToWindow::Working { busy: false }).expect("json");
        write
            .write_all(format!("{line}\n").as_bytes())
            .await
            .expect("sent");
        std::future::pending::<()>().await;
    });

    let (ended, got) = reach(&running.home, build()).await;

    assert_eq!(ended.err().as_deref(), Some(OTHER_BUILD));
    assert!(got.is_empty(), "{got:?}");
}

#[tokio::test]
async fn a_daemon_of_the_same_build_connects_the_window() {
    let (channel, address) = AppChannel::bind(Secret::new(String::from("secret"))).expect("bound");
    let running = running("same-build", address.port());
    let channel = Arc::new(channel);
    let serving = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = serving.run(Arc::new(Nobody)).await;
    });
    let (updates, mut heard) = mpsc::unbounded_channel();
    let (say, mut said) = mpsc::unbounded_channel();
    let home = running.home.clone();
    let linked = tokio::spawn(async move {
        let mut daemon = Daemon::Seen;
        session(&home, build(), &updates, &mut said, &mut daemon).await
    });

    assert_eq!(heard.recv().await, Some(Update::Connected));
    assert_eq!(
        heard.recv().await,
        Some(Update::Event(ToWindow::Working { busy: false }))
    );
    drop(say);
    assert!(matches!(
        linked.await.expect("ran"),
        Ok(Ended::WindowClosed)
    ));
}

struct Nobody;

impl Inbox for Nobody {
    fn push(&self, _incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        Box::pin(async { Ok(()) })
    }
}

fn reached(updates: Vec<Update>) -> Option<Update> {
    let (sent, heard) = mpsc::unbounded_channel();
    let (say, _said) = mpsc::unbounded_channel();
    for update in updates {
        sent.send(update).expect("sent");
    }
    drop(sent);
    let link = Link {
        updates: heard,
        say,
    };
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime")
        .block_on(link.reached())
        .map(|(_, update)| update)
}

#[test]
fn a_link_is_reached_past_the_moments_dotori_starts() {
    let starting = || Update::Down(String::from(STARTING));
    assert_eq!(
        reached(vec![starting(), starting(), Update::Connected]),
        Some(Update::Connected)
    );
    assert_eq!(
        reached(vec![
            starting(),
            Update::Down(String::from(COULD_NOT_START))
        ]),
        Some(Update::Down(String::from(COULD_NOT_START))),
        "a link that stays down hands over why"
    );
    assert_eq!(reached(vec![starting(), Update::Gone]), None);
    assert_eq!(reached(vec![starting()]), None, "the link ended");
}

#[test]
fn what_follows_the_welcome_waits_in_the_reached_link() {
    let (sent, heard) = mpsc::unbounded_channel();
    let (say, _said) = mpsc::unbounded_channel();
    sent.send(Update::Connected).expect("sent");
    sent.send(Update::Down(String::from(SILENT))).expect("sent");
    let link = Link {
        updates: heard,
        say,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime");
    let (mut link, _) = runtime.block_on(link.reached()).expect("reached");
    assert_eq!(
        link.updates.try_recv().ok(),
        Some(Update::Down(String::from(SILENT)))
    );
}

#[test]
fn a_backlog_starting_over_reads_as_connecting_again() {
    let (updates, mut read) = mpsc::unbounded_channel();

    assert!(matches!(
        forward(&updates, r#"{"kind":"again"}"#),
        Heard::Passed
    ));
    assert!(matches!(
        forward(&updates, r#"{"kind":"live"}"#),
        Heard::Passed
    ));

    assert_eq!(read.try_recv().ok(), Some(Update::Connected));
    assert_eq!(read.try_recv().ok(), Some(Update::Event(ToWindow::Live)));
}

#[tokio::test]
async fn a_quitting_dotori_closes_the_window_at_once_while_it_still_holds_the_lock() {
    let (channel, address) = AppChannel::bind(Secret::new(String::from("secret"))).expect("bound");
    let running = running("quitting", address.port());
    let channel = Arc::new(channel);
    let serving = Arc::clone(&channel);
    tokio::spawn(async move {
        let _ = serving.run(Arc::new(Nobody)).await;
    });
    let (updates, mut heard) = mpsc::unbounded_channel();
    let (_say, said) = mpsc::unbounded_channel();
    let kept = tokio::spawn(keep(running.home.clone(), build(), updates, said));
    assert_eq!(heard.recv().await, Some(Update::Connected));

    channel.quit().await;

    let mut after = Vec::new();
    while let Some(update) = heard.recv().await {
        after.push(update);
    }
    assert_eq!(
        after.last(),
        Some(&Update::Gone),
        "the window closes rather than show the link down: {after:?}"
    );
    assert!(
        !after.iter().any(|update| matches!(update, Update::Down(_))),
        "{after:?}"
    );
    kept.await.expect("the link ended");
    assert!(Exclusive::held(&running.home.lock()).expect("looked"));
}

#[tokio::test]
async fn a_window_whose_first_word_is_that_dotori_quits_closes() {
    let (channel, address) = AppChannel::bind(Secret::new(String::from("secret"))).expect("bound");
    let running = running("quit-first", address.port());
    tokio::spawn(async move {
        let _ = channel.quit().await;
        let _ = channel.run(Arc::new(Nobody)).await;
    });

    let (ended, got) = reach(&running.home, build()).await;

    assert!(matches!(ended, Ok(Ended::Quitting)), "{ended:?}");
    assert!(got.is_empty(), "{got:?}");
}
