use std::io::Read;
use std::io::Write;
use std::net::TcpListener;
use std::net::TcpStream;
use std::path::PathBuf;

use dotori_testing::folder;
use serde_json::json;

use super::*;
use crate::home::Home;
use crate::settings::RelaySettings;

fn reply(base: &str, line: &str, body: &str) -> (u16, String, String) {
    let none = String::new();
    let path = line.split(' ').nth(1).unwrap_or_default();
    match path {
        "/mcp" => (
            401,
            format!(
                "www-authenticate: Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\"\r\n"
            ),
            none,
        ),
        "/.well-known/oauth-protected-resource/mcp" => (
            200,
            none,
            json!({ "resource": format!("{base}/mcp"), "authorization_servers": [format!("{base}/auth")] })
                .to_string(),
        ),
        "/.well-known/oauth-authorization-server/auth" => (
            200,
            none,
            json!({
                "issuer": format!("{base}/auth"),
                "authorization_endpoint": format!("{base}/auth/authorize"),
                "token_endpoint": format!("{base}/auth/token"),
                "code_challenge_methods_supported": ["S256"],
            })
            .to_string(),
        ),
        "/auth/token" if body.contains("code=good") => (
            200,
            none,
            json!({ "access_token": "a1", "token_type": "Bearer" }).to_string(),
        ),
        "/auth/token" => (400, none, json!({ "error": "invalid_grant" }).to_string()),
        _ => (404, String::new(), none),
    }
}

fn answer(mut stream: TcpStream, base: &str) {
    let mut read = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let Ok(n @ 1..) = stream.read(&mut buffer) else {
            return;
        };
        read.extend_from_slice(&buffer[..n]);
        let text = String::from_utf8_lossy(&read).into_owned();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let length = head
            .to_ascii_lowercase()
            .lines()
            .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
            .unwrap_or(0);
        if body.len() < length {
            continue;
        }
        let (status, headers, said) = reply(base, head, body);
        let _ = write!(
            stream,
            "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{said}",
            said.len()
        );
        return;
    }
}

fn server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
    let base = format!("http://{}", listener.local_addr().expect("an address"));
    let served = base.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            answer(stream, &served);
        }
    });
    base
}

struct Kept {
    logins: Logins,
    pages: Pages,
    path: PathBuf,
}

fn kept(name: &str) -> Kept {
    let home = Home { root: folder(name) };
    let pages = Pages::new(&home);
    Kept {
        logins: Logins::new(&pages),
        path: home.settings(),
        pages,
    }
}

impl Kept {
    fn login(&self) -> Option<ConnectorLogin> {
        let mut list = ConnectorList::default();
        self.logins.show_in(&mut list);
        list.login.map(|login| *login)
    }

    fn until(&self, done: impl Fn(Option<&ConnectorLogin>) -> bool) -> Option<ConnectorLogin> {
        for _ in 0..100 {
            let (turn, _) = self.logins.turn(None);
            let login = self.login();
            if done(login.as_ref()) {
                return login;
            }
            self.logins.turn(Some(turn));
        }
        panic!("the sign-in stays at {:?}", self.login());
    }

    fn opened(&self) -> ConnectorLogin {
        self.until(|login| login.is_some_and(|login| !login.url.is_empty()))
            .expect("a sign-in")
    }

    fn back(&self, address: String) {
        self.logins.step(LoginStep::Back {
            address: Secret::new(address),
        });
    }

    fn servers(&self) -> Vec<RelaySettings> {
        Settings::load(&self.path).expect("settings").mcp
    }
}

fn draft(base: &str, client: Option<&str>) -> Draft {
    Draft {
        server: RelaySettings {
            name: String::from("notes"),
            url: Some(format!("{base}/mcp")),
            client_id: client.map(str::to_owned),
            ..RelaySettings::default()
        },
        token: None,
        client_secret: None,
    }
}

fn ended_at(url: &str, code: &str) -> String {
    let url = dotori_mcp::fetch::Url::parse(url).expect("a URL");
    let param = |key: &str| {
        url.query_pairs()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
            .expect("a parameter")
    };
    format!(
        "{}?code={code}&state={}",
        param("redirect_uri"),
        param("state")
    )
}

#[test]
fn a_new_connector_is_kept_once_the_browser_hands_back_where_it_ended() {
    let base = server();
    let kept = kept("login-new");
    kept.logins.add(draft(&base, Some("own")));
    let going = kept.opened();
    assert!(going.going && going.from_form && !going.alarm);
    assert_eq!(going.item, ADD_ITEM);
    assert!(going.url.starts_with(&format!("{base}/auth/authorize?")));
    assert_eq!(kept.servers(), [], "nothing is kept yet");

    kept.back(String::from("http://127.0.0.1/elsewhere"));
    let unfound = kept.login().expect("still going");
    assert!(unfound.going && unfound.alarm);

    kept.back(ended_at(&going.url, "good"));
    assert_eq!(kept.until(|login| login.is_none()), None);
    let [server] = &kept.servers()[..] else {
        panic!("one connector is kept");
    };
    let login = server.login.as_deref().expect("a login");
    let text = kept.pages.vault().get(login).expect("read").expect("kept");
    let credential = Credential::read(text.expose()).expect("a credential");
    assert_eq!(credential.access_token.expose(), "a1");
}

#[test]
fn a_sign_in_that_fails_says_why_and_keeps_nothing_new() {
    let base = server();
    let kept = kept("login-fails");
    kept.logins.add(draft(&base, None));
    let ended = kept
        .until(|login| login.is_some_and(|login| !login.going))
        .expect("an end");
    assert!(
        ended.asks_client && ended.alarm,
        "the server registers nobody"
    );

    kept.logins.add(draft(&base, Some("own")));
    let going = kept.opened();
    kept.back(ended_at(&going.url, "bad"));
    let ended = kept
        .until(|login| login.is_some_and(|login| !login.going))
        .expect("an end");
    assert!(ended.alarm && !ended.asks_client);
    assert_eq!(kept.servers(), []);
    kept.logins.step(LoginStep::Cancel);
    assert_eq!(kept.login(), None);
}

#[test]
fn a_kept_connector_signs_in_again_with_the_client_the_owner_types() {
    let base = server();
    let kept = kept("login-again");
    connector_add::keep(&kept.path, kept.pages.vault(), draft(&base, None), None).expect("kept");
    let start = |client: &str| {
        kept.logins.step(LoginStep::Start {
            name: String::from("notes"),
            client_id: client.to_owned(),
            client_secret: Secret::default(),
        });
    };
    start("");
    let ended = kept
        .until(|login| login.is_some_and(|login| !login.going))
        .expect("an end");
    assert!(ended.asks_client && !ended.alarm && !ended.from_form);
    assert_eq!(ended.item, mcp_id("notes"));

    start("own");
    let going = kept.opened();
    kept.back(ended_at(&going.url, "good"));
    kept.until(|login| login.is_none());
    let server = &kept.servers()[0];
    assert_eq!(server.client_id.as_deref(), Some("own"));
    assert!(server.login.is_some());

    start("");
    kept.opened();
    kept.logins.removed("other");
    assert!(kept.login().is_some());
    kept.logins.removed("notes");
    assert_eq!(kept.login(), None);
}
