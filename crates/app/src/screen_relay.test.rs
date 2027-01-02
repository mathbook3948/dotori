use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::now;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::wire::Hello;

use super::*;
use crate::door::Name;
use crate::main_session::MAIN_JOB;

const WAIT: Duration = Duration::from_secs(30);

struct FakeScreen {
    hellos: mpsc::UnboundedReceiver<Value>,
    heard: mpsc::UnboundedReceiver<String>,
    ended: mpsc::UnboundedReceiver<()>,
}

struct Fixed(Door);

impl BrowserScreen for Fixed {
    fn door(&self) -> BoxFuture<'_, Option<Door>> {
        Box::pin(async { Some(self.0.clone()) })
    }
}

async fn fake_screen() -> (FakeScreen, Option<Arc<dyn BrowserScreen>>) {
    fake_screen_in(json!({ "kind": "state", "card": { "id": 3, "title": "example.com" } })).await
}

async fn fake_screen_in(state: Value) -> (FakeScreen, Option<Arc<dyn BrowserScreen>>) {
    let (door, doorway) = dotori_link::door::open(Name::BrowserScreen).expect("opened");
    let mut proven = doorway.admit().expect("admitting");
    let (hellos_tx, hellos) = mpsc::unbounded_channel();
    let (heard_tx, heard) = mpsc::unbounded_channel();
    let (ended_tx, ended) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let Some(stream) = proven.next().await else {
                return;
            };
            let (hellos_tx, heard_tx, ended_tx) =
                (hellos_tx.clone(), heard_tx.clone(), ended_tx.clone());
            let state = state.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                let Ok(Some(hello)) = lines.next_line().await else {
                    return;
                };
                let hello: Value = serde_json::from_str(&hello).expect("hello");
                let _ = hellos_tx.send(hello);
                let frame = json!({ "kind": "frame", "jpeg": "", "width": 1, "height": 1 });
                let _ = write
                    .write_all(format!("{state}\n{frame}\n").as_bytes())
                    .await;
                while let Ok(Some(line)) = lines.next_line().await {
                    let _ = heard_tx.send(line);
                }
                let _ = ended_tx.send(());
            });
        }
    });
    (
        FakeScreen {
            hellos,
            heard,
            ended,
        },
        Some(Arc::new(Fixed(door))),
    )
}

async fn serve(relay: &Arc<ScreenRelay>) -> Door {
    let (door, doorway) = dotori_link::door::open(Name::Screen).expect("opened");
    tokio::spawn(Arc::clone(relay).serve(doorway.admit().expect("admitting")));
    door
}

struct Window {
    lines: tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
    write: tokio::net::tcp::OwnedWriteHalf,
}

impl Window {
    async fn open(door: &Door, quiet: bool) -> Self {
        let stream = door.dial().await.expect("dialed");
        let (read, mut write) = stream.into_split();
        let hello = json!({ "quiet": quiet });
        write
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .expect("greeted");
        Self {
            lines: BufReader::new(read).lines(),
            write,
        }
    }

    async fn next(&mut self) -> Option<Value> {
        let line = time::timeout(WAIT, self.lines.next_line())
            .await
            .expect("a line in time")
            .ok()??;
        Some(serde_json::from_str(&line).expect("json"))
    }

    async fn kinds(&mut self, wanted: usize) -> Vec<Value> {
        let mut seen = Vec::new();
        while seen.len() < wanted {
            seen.push(self.next().await.expect("a line"));
        }
        seen.sort_by_key(|line| line["kind"].as_str().unwrap_or_default().to_owned());
        seen
    }

    async fn say(&mut self, line: &Value) {
        self.write
            .write_all(format!("{line}\n").as_bytes())
            .await
            .expect("said");
    }
}

async fn heard<T>(channel: &mut mpsc::UnboundedReceiver<T>) -> T {
    time::timeout(WAIT, channel.recv())
        .await
        .expect("in time")
        .expect("open")
}

#[tokio::test]
async fn alone_a_window_sees_this_pcs_screen_and_answers_its_card() {
    let (mut screen, browser) = fake_screen().await;
    let relay = ScreenRelay::new(browser, Browsers::new());
    let door = serve(&relay).await;

    let mut window = Window::open(&door, false).await;
    let fill = json!({ "kind": "fill", "id": 3, "allow": true });
    window.say(&fill).await;

    assert_eq!(heard(&mut screen.hellos).await["quiet"], json!(false));
    let state = window.next().await.expect("a state");
    assert_eq!(state["card"]["id"], json!(3));
    assert_eq!(
        window.next().await.expect("a frame")["kind"],
        json!("frame")
    );
    assert_eq!(heard(&mut screen.heard).await, fill.to_string());
}

#[tokio::test]
async fn a_window_with_another_secret_is_turned_away() {
    let (screen, browser) = fake_screen().await;
    let relay = ScreenRelay::new(browser, Browsers::new());
    let door = serve(&relay).await;
    let wrong = Door {
        secret: dotori_secret::Secret::from("guess"),
        ..door
    };

    assert!(wrong.dial().await.is_err());
    assert!(screen.hellos.is_empty());
}

fn config(name: &str, listen: bool) -> HubConfig {
    HubConfig {
        identity: Identity::generate().expect("key"),
        device: name.to_owned(),
        name: name.to_owned(),
        address: None,
        listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
        keep: Arc::new(KeptInMemory::default()),
    }
}

async fn start(
    config: HubConfig,
    wanted: &[&str],
    browser: Option<Arc<dyn BrowserScreen>>,
) -> (Arc<ScreenRelay>, Linked) {
    let (hub, mut heard) = Hub::start(config).await.expect("started");
    let own = hub.own().to_owned();
    let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
    let linked = Linked { hub, keeper, own };
    let browsers = Browsers::new();
    let relay = ScreenRelay::new(browser.clone(), Arc::clone(&browsers));
    relay.link(linked.clone());
    browsers.link(linked.clone(), browser);
    {
        let linked = linked.clone();
        let relay = Arc::clone(&relay);
        tokio::spawn(async move {
            while let Some(heard) = heard.recv().await {
                linked.keeper.hear(&heard);
                browsers.hear(&heard);
                relay.hear(&heard);
            }
        });
    }
    (relay, linked)
}

struct TwoPcs {
    screen: FakeScreen,
    a_relay: Arc<ScreenRelay>,
    b_relay: Arc<ScreenRelay>,
    a: Linked,
    b: Linked,
}

async fn browser_on_b(name: &str) -> TwoPcs {
    let (screen, b_browser) = fake_screen().await;
    two_pcs(name, screen, b_browser, None).await
}

async fn two_pcs(
    name: &str,
    screen: FakeScreen,
    b_browser: Option<Arc<dyn BrowserScreen>>,
    a_browser: Option<Arc<dyn BrowserScreen>>,
) -> TwoPcs {
    let b_config = config(&format!("{name}-b"), true);
    let a_config = config(&format!("{name}-a"), false);
    let (b_relay, b) = start(b_config.clone(), &[MAIN_JOB], b_browser).await;
    let secret = b_config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: b_config.identity.public,
        secret,
        addresses: Vec::new(),
    };
    let hello = Hello {
        device: format!("{name}-a"),
        name: format!("{name}-a"),
        address: None,
        window: false,
        generation: None,
    };
    let address = b.hub.listening().expect("listening").to_string();
    join(
        &a_config.identity,
        &hello,
        &code,
        std::slice::from_ref(&address),
        a_config.keep.as_ref(),
    )
    .await
    .expect("joined");
    let (a_relay, a) = start(a_config, &[], a_browser).await;
    let mut holder = a.keeper.watch(MAIN_JOB).expect("watched");
    let b_key = b.own.clone();
    time::timeout(
        WAIT,
        holder.wait_for(|holder| holder.as_deref() == Some(b_key.as_str())),
    )
    .await
    .expect("a learns b runs the main session in time")
    .expect("watched");
    TwoPcs {
        screen,
        a_relay,
        b_relay,
        a,
        b,
    }
}

#[tokio::test]
async fn a_window_on_a_pc_without_the_browser_sees_the_card_of_the_pc_with_it() {
    let TwoPcs {
        mut screen,
        a_relay,
        ..
    } = browser_on_b("seen").await;
    let door = serve(&a_relay).await;

    let mut window = Window::open(&door, true).await;
    let seen = window.kinds(2).await;
    let fill = json!({ "kind": "fill", "id": 3, "allow": true });
    window.say(&fill).await;

    assert_eq!(seen[0]["kind"], json!("frame"));
    assert_eq!(seen[1]["card"]["title"], json!("example.com"));
    assert_eq!(heard(&mut screen.hellos).await["quiet"], json!(true));
    assert_eq!(heard(&mut screen.heard).await, fill.to_string());

    drop(window);
    heard(&mut screen.ended).await;
    assert!(a_relay.viewing.lock().expect("unpoisoned").is_empty());
}

#[tokio::test]
async fn a_window_goes_to_the_browser_of_another_pc_when_that_one_waits_for_the_owner() {
    let (screen, b_browser) = fake_screen_in(json!({ "kind": "state", "mode": "idle" })).await;
    let (_a_screen, a_browser) = fake_screen().await;
    let TwoPcs { b, b_relay, .. } = two_pcs("waits", screen, b_browser, a_browser).await;
    let door = serve(&b_relay).await;

    let title = time::timeout(WAIT, async {
        loop {
            let mut window = Window::open(&door, true).await;
            while let Some(line) = window.next().await {
                if let Some(title) = line["card"]["title"].as_str() {
                    return title.to_owned();
                }
            }
            time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the window of b shows the card of a in time");

    assert_eq!(title, "example.com");
    assert!(b.keeper.holds(MAIN_JOB), "b still runs the main session");
}

#[tokio::test]
async fn after_the_link_drops_a_window_connects_again_and_sees_the_card() {
    let TwoPcs {
        mut screen,
        a_relay,
        a,
        b,
        ..
    } = browser_on_b("relink").await;
    let door = serve(&a_relay).await;
    let mut window = Window::open(&door, false).await;
    window.kinds(2).await;
    heard(&mut screen.hellos).await;

    let filler = json!({ "kind": "filler", "text": "x".repeat(400) });
    let mut sent = 0;
    while sent < 100_000 && b.hub.send(&a.own, filler.clone()) {
        sent += 1;
    }
    assert!(sent < 100_000, "b dropped the link to a");
    loop {
        match window.next().await {
            None => break,
            Some(line) => assert_ne!(line["kind"], json!("card")),
        }
    }
    time::timeout(WAIT, async {
        while a.hub.line_of(&b.own).is_none() {
            time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("a and b link again in time");

    let mut window = Window::open(&door, false).await;
    assert_eq!(window.kinds(2).await[1]["card"]["id"], json!(3));
    heard(&mut screen.hellos).await;
}

#[test]
fn a_picture_that_may_not_arrive_waits_to_go_surely_until_a_newer_one_arrives() {
    let mut newest = Newest::default();
    assert!(!newest.unsure());

    newest.framed(json!({ "n": 1 }), false);
    assert!(newest.unsure());
    newest.framed(json!({ "n": 2 }), false);
    assert_eq!(
        newest.settle(),
        Some(json!({ "n": 2 })),
        "only the newest goes"
    );
    assert!(!newest.unsure());

    newest.framed(json!({ "n": 3 }), false);
    newest.framed(json!({ "n": 4 }), true);
    assert!(
        !newest.unsure(),
        "a newer picture that arrives makes it worthless"
    );
    assert_eq!(newest.settle(), None);
}
