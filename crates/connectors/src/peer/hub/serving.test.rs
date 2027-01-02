use std::net::IpAddr;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::hex;
use dotori_link::page;
use dotori_link::wire::Hello;
use dotori_link::wire::Start;
use dotori_secret::Secret;
use tokio_tungstenite::MaybeTlsStream;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::*;
use crate::peer::hub::Door;
use crate::peer::hub::Doorway;
use crate::peer::hub::HubConfig;
use crate::peer::hub::Keep;
use crate::peer::hub::KeptInMemory;
use crate::peer::now;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Pc {
    hub: Arc<Hub>,
    keep: Arc<KeptInMemory>,
    public_key: [u8; dotori_link::KEY],
    at: SocketAddr,
    folder: tempfile::TempDir,
}

impl Pc {
    async fn start(lines: bool, page: bool) -> Self {
        let folder = tempfile::tempdir().expect("folder");
        let web = folder.path().join("web");
        std::fs::create_dir(&web).expect("made");
        std::fs::write(folder.path().join("secret.json"), "secret").expect("written");
        std::fs::write(web.join("index.html"), "<p>dotori").expect("written");
        std::fs::write(web.join("app.js"), "plain").expect("written");
        std::fs::write(web.join("app.js.gz"), "packed").expect("written");
        std::fs::write(web.join("notes.txt"), "unknown kind").expect("written");
        let keep = Arc::new(KeptInMemory::default());
        let identity = Identity::generate().expect("key");
        let public_key = identity.public;
        let (hub, _heard) = Hub::start(HubConfig {
            identity,
            device: String::from("pc"),
            name: String::from("PC"),
            address: None,
            listen: Some("127.0.0.1:0".parse().expect("address")),
            keep: Arc::clone(&keep) as Arc<dyn Keep>,
        })
        .await
        .expect("started");
        hub.set_door(Door {
            lines,
            page: page.then_some(web),
        });
        let at = hub.listening().expect("listening");
        Self {
            hub,
            keep,
            public_key,
            at,
            folder,
        }
    }

    async fn get(&self, path: &str, more: &str) -> String {
        let mut stream = TcpStream::connect(self.at).await.expect("connected");
        let asked = format!("GET {path} HTTP/1.1\r\nHost: pc\r\nConnection: close\r\n{more}\r\n");
        stream.write_all(asked.as_bytes()).await.expect("sent");
        let mut answer = Vec::new();
        let _ = time::timeout(Duration::from_secs(15), stream.read_to_end(&mut answer))
            .await
            .expect("answered or hung up");
        String::from_utf8(answer).expect("text")
    }

    async fn socket(&self, origin: Option<&str>) -> Option<Socket> {
        self.socket_at(LINE, origin).await
    }

    async fn socket_at(&self, line: &str, origin: Option<&str>) -> Option<Socket> {
        let mut request = format!("ws://{}{line}", self.at)
            .into_client_request()
            .expect("request");
        let own = format!("http://{}", self.at);
        let origin = origin.unwrap_or(&own);
        request
            .headers_mut()
            .insert("origin", origin.parse().expect("header"));
        connect_async(request).await.ok().map(|(socket, _)| socket)
    }
}

fn hello() -> Hello {
    Hello {
        device: String::from("browser"),
        name: String::from("Browser"),
        address: None,
        window: true,
        generation: None,
    }
}

async fn send(socket: &mut Socket, window: &mut page::Window) {
    let bytes = window.take();
    socket
        .send(Message::Binary(bytes.into()))
        .await
        .expect("sent");
}

async fn over(socket: &mut Socket) -> bool {
    time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(message)) = socket.next().await {
            if message.is_close() {
                break;
            }
        }
    })
    .await
    .is_ok()
}

async fn open(pc: &Pc, identity: &Identity, start: Start) -> Option<(Socket, page::Window)> {
    let mut socket = pc.socket(None).await?;
    let mut window =
        page::Window::start(identity, &hello(), &pc.public_key, start).expect("started");
    send(&mut socket, &mut window).await;
    while window.answered().is_none() {
        let Some(Ok(Message::Binary(bytes))) = socket.next().await else {
            return None;
        };
        window.hear(&bytes).ok()?;
    }
    send(&mut socket, &mut window).await;
    Some((socket, window))
}

async fn joined(pc: &Pc) -> Identity {
    let identity = Identity::generate().expect("key");
    let secret = pc.keep.open_invite(now() + 600).expect("invite");
    let (mut socket, _) = open(pc, &identity, Start::Join(secret))
        .await
        .expect("joined");
    assert!(over(&mut socket).await, "a join ends once it is approved");
    let book = pc.keep.book().expect("book");
    assert!(
        book.find(&hex(&identity.public))
            .is_some_and(|peer| peer.window)
    );
    identity
}

#[tokio::test]
async fn a_port_closed_to_browsers_answers_no_request() {
    let pc = Pc::start(true, false).await;

    assert_eq!(pc.get("/", "").await, "");
    assert!(pc.socket(None).await.is_none());
}

#[tokio::test]
async fn a_browser_gets_the_files_of_the_page_and_nothing_else() {
    let pc = Pc::start(true, true).await;

    let first = pc.get("/", "").await;
    assert!(first.starts_with("HTTP/1.1 200"), "{first}");
    assert!(first.ends_with("<p>dotori"), "{first}");
    assert!(first.contains("frame-ancestors 'none'"), "{first}");
    for screen in ["/settings", "/connectors/new"] {
        assert!(pc.get(screen, "").await.ends_with("<p>dotori"), "{screen}");
    }
    assert!(pc.get("/app.js", "").await.ends_with("plain"));
    let packed = pc.get("/app.js", "Accept-Encoding: br, gzip\r\n").await;
    assert!(packed.contains("content-encoding: gzip"), "{packed}");
    assert!(packed.ends_with("packed"), "{packed}");
    assert!(pc.folder.path().join("secret.json").exists());
    for missing in [
        "/../secret.json",
        "/%2e%2e/secret.json",
        "//secret.json",
        "/..\\secret.json",
        "/notes.txt",
        "/none.js",
    ] {
        let answer = pc.get(missing, "").await;
        assert!(answer.starts_with("HTTP/1.1 404"), "{missing}: {answer}");
    }
}

#[tokio::test]
async fn a_file_the_browser_has_is_not_sent_again_until_it_changes() {
    let pc = Pc::start(true, true).await;
    let app = pc.folder.path().join("web").join("app.js");

    let first = pc.get("/app.js", "").await;
    let tag = first
        .lines()
        .find_map(|line| line.strip_prefix("etag: "))
        .expect("a tag");
    let has = format!("If-None-Match: {tag}\r\n");
    let again = pc.get("/app.js", &has).await;
    assert!(again.starts_with("HTTP/1.1 304"), "{again}");

    std::fs::write(&app, "a newer build").expect("written");
    let newer = pc.get("/app.js", &has).await;
    assert!(newer.ends_with("a newer build"), "{newer}");
}

#[tokio::test]
async fn a_page_joins_with_a_code_then_talks_until_the_port_closes_to_browsers() {
    let pc = Pc::start(false, true).await;
    let mut windows = pc.hub.windows().expect("windows");
    let identity = joined(&pc).await;

    let (mut socket, _window) = open(&pc, &identity, Start::Link).await.expect("open");
    let served = time::timeout(Duration::from_secs(5), windows.recv())
        .await
        .expect("in time")
        .expect("a window");
    assert_eq!(served.line.public_key, identity.public);
    assert_eq!(served.line.hello.name, "Browser");

    pc.hub.set_door(Door {
        lines: true,
        page: None,
    });
    assert!(over(&mut socket).await);
}

#[tokio::test]
async fn a_key_the_owner_did_not_approve_opens_nothing_from_a_page() {
    let pc = Pc::start(true, true).await;
    let stranger = Identity::generate().expect("key");

    assert!(open(&pc, &stranger, Start::Link).await.is_none());
}

#[tokio::test]
async fn a_page_that_opens_a_socket_and_says_nothing_is_hung_up() {
    let pc = Pc::start(true, true).await;
    let mut socket = pc.socket(None).await.expect("open");

    let hung_up = time::timeout(dotori_link::wire::HANDSHAKE_WAIT, over(&mut socket)).await;

    assert_eq!(hung_up, Ok(true));
}

#[tokio::test]
async fn a_page_of_another_site_opens_no_line() {
    let pc = Pc::start(true, true).await;

    assert!(pc.socket(Some("https://example.com")).await.is_none());
    assert!(pc.socket(Some("null")).await.is_none());
    assert!(pc.socket(None).await.is_some());
}

#[tokio::test]
async fn a_port_open_only_to_browsers_takes_no_line_of_dotori_itself() {
    let pc = Pc::start(false, true).await;
    let identity = joined(&pc).await;
    let dialed = || async {
        let stream = TcpStream::connect(pc.at).await.expect("connected");
        dotori_link::wire::dial(stream, &identity, &pc.public_key, Start::Link, &hello()).await
    };

    assert!(dialed().await.is_err());
    pc.hub.set_door(Door {
        lines: true,
        page: Some(pc.folder.path().join("web")),
    });
    assert!(dialed().await.is_ok());
}

#[tokio::test]
async fn one_address_holds_only_so_many_connections_of_browsers() {
    let pc = Pc::start(true, true).await;
    let mut held = Vec::new();
    for _ in 0..BROWSING_FROM_ONE {
        let mut stream = TcpStream::connect(pc.at).await.expect("connected");
        stream.write_all(b"GET / HTTP/1.1\r\n").await.expect("sent");
        held.push(stream);
    }
    time::timeout(Duration::from_secs(5), async {
        while !pc.get("/", "").await.is_empty() {}
        held.clear();
        while pc.get("/", "").await.is_empty() {}
    })
    .await
    .expect("refused while full, and let in once there is room");
}

async fn kept_open(pc: &Pc) -> TcpStream {
    let mut stream = TcpStream::connect(pc.at).await.expect("connected");
    stream
        .write_all(b"HEAD / HTTP/1.1\r\nHost: pc\r\n\r\n")
        .await
        .expect("sent");
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        let read = stream.read_buf(&mut answer).await.expect("answered");
        assert_ne!(read, 0, "still open");
    }
    stream
}

#[tokio::test]
async fn connections_a_browser_is_done_with_make_room_for_the_ones_that_arrive() {
    let pc = Pc::start(true, true).await;
    let mut kept = Vec::new();
    for _ in 0..BROWSING_FROM_ONE {
        kept.push(kept_open(&pc).await);
    }
    assert!(pc.socket(None).await.is_some(), "the line gets a place");
    let _another = kept_open(&pc).await;
    for stream in kept.iter_mut().take(2) {
        assert_eq!(stream.read_u8().await.ok(), None, "the oldest left");
    }
}

#[tokio::test]
async fn pages_the_owner_opened_together_all_join() {
    let pc = Pc::start(true, true).await;
    pc.hub.know_owner_by(|_| true);
    let own = Start::Join(pc.own_code().await.expect("a link").secret);
    let joined =
        futures_util::future::join_all((0..3).map(|_| joined_at(&pc, OWN_LINE, own))).await;
    assert!(joined.iter().all(Option::is_some));
}

#[test]
fn a_doorway_counts_all_addresses_together_and_each_alone() {
    let doorway = Doorway::new(3, 2);
    let one = IpAddr::from([10, 0, 0, 1]);
    let other = IpAddr::from([10, 0, 0, 2]);
    let first = doorway.enter(one).expect("room");
    let _second = doorway.enter(one).expect("room");
    assert!(doorway.enter(one).is_none());
    let _third = doorway.enter(other).expect("room");
    assert!(doorway.enter(other).is_none());
    drop(first);
    assert!(doorway.enter(one).is_some());
}

impl Pc {
    async fn ask(&self, method: &str, host: &str, origin: &str) -> String {
        let mut stream = TcpStream::connect(self.at).await.expect("connected");
        let asked = format!(
            "{method} {OWN} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{origin}\r\n\
             Content-Length: 0\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(asked.as_bytes()).await.expect("sent");
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.expect("answered");
        answer
    }

    async fn own_code(&self) -> Option<Code> {
        let at = self.at.to_string();
        let answer = self.ask("POST", &at, &at).await;
        Code::read(answer.split_once("\r\n\r\n")?.1)
    }
}

async fn joined_at(pc: &Pc, line: &str, start: Start) -> Option<Identity> {
    let identity = Identity::generate().expect("key");
    let mut socket = pc.socket_at(line, None).await?;
    let mut window =
        page::Window::start(&identity, &hello(), &pc.public_key, start).expect("started");
    send(&mut socket, &mut window).await;
    while window.answered().is_none() {
        let Some(Ok(Message::Binary(bytes))) = socket.next().await else {
            return None;
        };
        window.hear(&bytes).ok()?;
    }
    send(&mut socket, &mut window).await;
    assert!(over(&mut socket).await);
    Some(identity)
}

#[tokio::test]
async fn a_page_the_owner_opened_joins_without_an_invite_and_leaves_the_one_handed_out() {
    let pc = Pc::start(true, true).await;
    pc.hub
        .know_owner_by(|visit| visit.from.ip() == visit.to.ip());
    let handed_out = pc.keep.open_invite(now() + 600).expect("invite");
    let code = pc.own_code().await.expect("a link");
    assert_eq!(code.public_key, pc.public_key);

    let own = Start::Join(code.secret);
    assert!(joined_at(&pc, LINE, own).await.is_none());
    for _ in 0..2 {
        let identity = joined_at(&pc, OWN_LINE, own).await.expect("joined");
        assert!(open(&pc, &identity, Start::Link).await.is_some());
    }
    assert!(pc.keep.invite().is_some());
    let guest = Start::Join(handed_out);
    assert!(joined_at(&pc, OWN_LINE, guest).await.is_none());
    assert!(joined_at(&pc, LINE, guest).await.is_some());
}

#[tokio::test]
async fn nobody_but_the_owners_own_page_is_given_the_link() {
    let pc = Pc::start(true, true).await;
    let at = pc.at.to_string();
    assert!(pc.own_code().await.is_none(), "nothing tells the owner");
    assert!(
        joined_at(&pc, OWN_LINE, Start::Join(Secret::new([7; 16])))
            .await
            .is_none()
    );

    pc.hub.know_owner_by(|_| true);
    let status = |answer: String| answer.split(' ').nth(1).map(str::to_owned);
    for (method, host, origin, said) in [
        ("POST", at.as_str(), at.as_str(), "200"),
        ("GET", &at, &at, "405"),
        ("POST", &at, "elsewhere.example", "403"),
        ("POST", "elsewhere.example", "elsewhere.example", "403"),
    ] {
        let answer = pc.ask(method, host, origin).await;
        assert_eq!(
            status(answer).as_deref(),
            Some(said),
            "{method} {host} {origin}"
        );
    }
}
