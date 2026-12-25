use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::now;
use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::message::Incoming;
use dotori_link::Identity;
use dotori_link::away;
use dotori_link::hex;
use dotori_link::notice::Pusher;
use dotori_link::window::FromWindow;
use dotori_link::wire::Hello;
use dotori_secret::Secret;
use tokio::time;

use super::*;
use crate::home::Home;
use crate::main_session::MAIN_JOB;

const WAIT: Duration = Duration::from_secs(30);

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Ignore;

impl Inbox for Ignore {
    fn push(&self, _: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        Box::pin(async { Ok(()) })
    }
}

struct Pc {
    home: Home,
    store: PcStore,
    seats: Arc<Seats>,
    linked: Linked,
    identity: Identity,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home.root);
    }
}

impl Pc {
    fn address(&self) -> String {
        self.linked.hub.listening().expect("listening").to_string()
    }

    fn approve(&self, key: &str, address: Option<String>, window: bool) {
        self.store
            .edit_book(&mut |book| {
                book.approve(Peer {
                    device: key[..6].to_owned(),
                    public_key: key.to_owned(),
                    address: address.clone(),
                    since: now(),
                    heard: now(),
                    window,
                    ..Peer::default()
                })
            })
            .expect("approved");
    }

    fn asleep(&self) -> Vec<String> {
        let seats = self.seats.asleep().expect("read");
        seats.into_iter().map(|(phone, _)| phone).collect()
    }
}

async fn pc(wanted: &[&str]) -> Pc {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let home = Home {
        root: std::env::temp_dir().join(format!("dotori-seats-{}-{n}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    let store = PcStore::new(&home);
    let identity = Identity::generate().expect("key");
    let (hub, mut heard) = Hub::start(HubConfig {
        identity: identity.clone(),
        device: format!("pc-{n}"),
        name: format!("PC {n}"),
        address: None,
        listen: Some("127.0.0.1:0".parse().expect("address")),
        keep: Arc::new(store.clone()),
    })
    .await
    .expect("started");
    let own = hub.own().to_owned();
    let linked = Linked {
        keeper: Keeper::start(Arc::clone(&hub), own.clone(), wanted),
        hub,
        own,
    };
    let (app, _) = AppChannel::bind().expect("bound");
    app.serve_windows(linked.hub.windows().expect("windows"));
    let app = Arc::new(app);
    let seats = Seats::new(Arc::clone(&app), store.clone());
    seats.link(linked.clone());
    tokio::spawn(keep(app.seats(), Arc::clone(&seats)));
    tokio::spawn(share(Arc::clone(&seats), linked.clone()));
    tokio::spawn(async move { app.run(Arc::new(Ignore)).await });
    let (hearing, keeper) = (Arc::clone(&seats), Arc::clone(&linked.keeper));
    tokio::spawn(async move {
        while let Some(heard) = heard.recv().await {
            keeper.hear(&heard);
            hearing.hear(&heard);
        }
    });
    Pc {
        home,
        store,
        seats,
        linked,
        identity,
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    time::timeout(WAIT, async {
        while !done() {
            time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("in time: {what}"));
}

async fn two_pcs() -> (Pc, Pc) {
    let main = pc(&[MAIN_JOB]).await;
    let other = pc(&[]).await;
    other.approve(&main.linked.own, None, false);
    main.approve(&other.linked.own, Some(other.address()), false);
    until("the main session has its PC", || {
        main.linked.runs_main() && main.linked.hub.line_of(&other.linked.own).is_some()
    })
    .await;
    (main, other)
}

fn seat(address: &str) -> Seat {
    Seat {
        address: Secret::from(address),
        seal: Secret::from("seal"),
        pusher: Pusher::Apple,
    }
}

async fn open(phone: &Identity, pc: &Pc) -> away::Window {
    let hello = Hello {
        device: String::from("phone"),
        name: String::from("Phone"),
        address: None,
        window: true,
    };
    away::open(phone, &hello, &pc.identity.public, &[pc.address()])
        .await
        .expect("opened")
}

#[tokio::test]
async fn a_phone_that_spoke_to_another_pc_is_pushed_by_the_main_one_alone_once_it_sleeps() {
    let (main, other) = two_pcs().await;
    let phone = Identity::generate().expect("key");
    let key = hex(&phone.public);
    main.approve(&key, None, true);
    until("the other PC knows the phone", || {
        other.store.book().expect("read").find(&key).is_some()
    })
    .await;

    let line = open(&phone, &other).await;
    assert!(line.say(&FromWindow::Notices {
        stays: true,
        push: Some(seat("one")),
    }));
    until("the seat is on the main PC", || {
        main.store.seats().expect("read") == [(key.clone(), seat("one"))]
    })
    .await;
    until("the main PC knows the phone hears the other", || {
        main.asleep().is_empty()
    })
    .await;
    assert!(other.asleep().is_empty());

    drop(line);
    until("the main PC pushes to it", || {
        main.asleep() == [key.clone()]
    })
    .await;
    assert!(other.asleep().is_empty());
}

#[tokio::test]
async fn nothing_is_pushed_while_the_owner_sees_the_conversation_on_another_pc() {
    let (main, other) = two_pcs().await;
    let [tablet, phone] = [(); 2].map(|()| Identity::generate().expect("key"));
    let key = hex(&phone.public);
    for device in [&tablet, &phone] {
        main.approve(&hex(&device.public), None, true);
        other.approve(&hex(&device.public), None, true);
    }
    main.seats.keep(&key, Some(&seat("one"))).expect("kept");
    assert_eq!(main.asleep(), std::slice::from_ref(&key));

    let line = open(&tablet, &other).await;
    assert!(line.say(&FromWindow::Watched {
        watched: true,
        topic: None,
    }));
    until("the main PC holds its pushes", || main.asleep().is_empty()).await;

    assert!(line.say(&FromWindow::Watched {
        watched: false,
        topic: None,
    }));
    until("the main PC pushes again", || {
        main.asleep() == [key.clone()]
    })
    .await;
}

#[tokio::test]
async fn pcs_that_link_later_keep_what_the_phone_said_last() {
    let main = pc(&[MAIN_JOB]).await;
    let other = pc(&[]).await;
    main.store
        .keep_seat("moved", Some(&seat("old")))
        .expect("kept");
    main.store
        .keep_seat("off", Some(&seat("old")))
        .expect("kept");
    time::sleep(Duration::from_millis(5)).await;
    other
        .store
        .keep_seat("moved", Some(&seat("new")))
        .expect("kept");
    other.store.keep_seat("off", None).expect("kept");

    other.approve(&main.linked.own, None, false);
    main.approve(&other.linked.own, Some(other.address()), false);

    until("both keep the last", || {
        [&main, &other]
            .iter()
            .all(|pc| pc.store.seats().expect("read") == [(String::from("moved"), seat("new"))])
    })
    .await;
}
