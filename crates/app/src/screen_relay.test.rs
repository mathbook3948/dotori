use std::path::PathBuf;

use dotori_connectors::peer::Code;
use dotori_connectors::peer::Identity;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::now;
use dotori_connectors::peer::wire::Hello;

use super::*;
use crate::home::Home;

const WAIT: Duration = Duration::from_secs(30);

struct FakeScreen {
    hellos: mpsc::UnboundedReceiver<Value>,
    heard: mpsc::UnboundedReceiver<String>,
    ended: mpsc::UnboundedReceiver<()>,
}

fn home(name: &str) -> Home {
    let root: PathBuf =
        std::env::temp_dir().join(format!("dotori-screen-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("folder");
    Home { root }
}

async fn fake_screen(store: &PcStore) -> FakeScreen {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
    let door = Door {
        port: listener.local_addr().expect("address").port(),
        token: door::token().expect("token"),
    };
    store
        .open_door(door::BROWSER_SCREEN, &door)
        .expect("opened");
    let (hellos_tx, hellos) = mpsc::unbounded_channel();
    let (heard_tx, heard) = mpsc::unbounded_channel();
    let (ended_tx, ended) = mpsc::unbounded_channel();
    let token = door.token.expose().clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let (hellos_tx, heard_tx, ended_tx) =
                (hellos_tx.clone(), heard_tx.clone(), ended_tx.clone());
            let token = token.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                let Ok(Some(hello)) = lines.next_line().await else {
                    return;
                };
                let hello: Value = serde_json::from_str(&hello).expect("hello");
                if hello.get("token").and_then(Value::as_str) != Some(token.as_str()) {
                    return;
                }
                let _ = hellos_tx.send(hello);
                let state = json!({ "kind": "state", "card": { "id": 3, "title": "example.com" } });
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
    FakeScreen {
        hellos,
        heard,
        ended,
    }
}

async fn serve(relay: &Arc<ScreenRelay>) -> Door {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
    let door = Door {
        port: listener.local_addr().expect("address").port(),
        token: door::token().expect("token"),
    };
    tokio::spawn(Arc::clone(relay).serve(listener, door.token.clone()));
    door
}

struct Window {
    lines: tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
    write: tokio::net::tcp::OwnedWriteHalf,
}

impl Window {
    async fn open(door: &Door, quiet: bool) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", door.port))
            .await
            .expect("connected");
        let (read, mut write) = stream.into_split();
        let hello = json!({ "token": door.token.expose(), "quiet": quiet });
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
    let home = home("alone");
    let store = PcStore::new(&home);
    let mut screen = fake_screen(&store).await;
    let relay = ScreenRelay::new(store);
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
async fn a_window_with_another_token_is_turned_away() {
    let home = home("token");
    let store = PcStore::new(&home);
    let mut screen = fake_screen(&store).await;
    let relay = ScreenRelay::new(store);
    let door = serve(&relay).await;
    let wrong = Door {
        port: door.port,
        token: door::token().expect("token"),
    };

    let mut window = Window::open(&wrong, false).await;

    assert_eq!(window.next().await, None);
    assert!(screen.hellos.try_recv().is_err());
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

async fn start(config: HubConfig, wanted: &[&str], store: PcStore) -> (Arc<ScreenRelay>, Linked) {
    let (hub, mut heard) = Hub::start(config).await.expect("started");
    let own = hub.own().to_owned();
    let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
    let linked = Linked { hub, keeper, own };
    let relay = ScreenRelay::new(store);
    relay.link(linked.clone());
    {
        let linked = linked.clone();
        let relay = Arc::clone(&relay);
        tokio::spawn(async move {
            while let Some(heard) = heard.recv().await {
                linked.keeper.hear(&heard);
                relay.hear(&heard);
            }
        });
    }
    (relay, linked)
}

struct TwoPcs {
    screen: FakeScreen,
    a_relay: Arc<ScreenRelay>,
    a: Linked,
    b: Linked,
}

async fn browser_on_b(name: &str) -> TwoPcs {
    let b_home = home(&format!("{name}-b"));
    let b_store = PcStore::new(&b_home);
    let screen = fake_screen(&b_store).await;
    let b_config = config(&format!("{name}-b"), true);
    let a_config = config(&format!("{name}-a"), false);
    let (_, b) = start(b_config.clone(), &[BROWSER_JOB], b_store).await;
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
    let a_home = home(&format!("{name}-a"));
    let (a_relay, a) = start(a_config, &[], PcStore::new(&a_home)).await;
    let mut holder = a.keeper.watch(BROWSER_JOB).expect("watched");
    let b_key = b.own.clone();
    time::timeout(
        WAIT,
        holder.wait_for(|holder| holder.as_deref() == Some(b_key.as_str())),
    )
    .await
    .expect("a learns b holds the browser in time")
    .expect("watched");
    TwoPcs {
        screen,
        a_relay,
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
async fn after_the_link_drops_a_window_connects_again_and_sees_the_card() {
    let TwoPcs {
        mut screen,
        a_relay,
        a,
        b,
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
