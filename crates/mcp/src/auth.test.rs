use serde_json::json;

use super::*;

fn asked(logins: &mut Challenges<()>, request: &str, origin: &str) -> u64 {
    logins.ask(
        (),
        json!(request),
        Some(String::from("s")),
        origin.to_owned(),
    )
}

#[test]
fn each_login_waits_under_its_own_number_oldest_shown_first() {
    let mut logins = Challenges::default();
    let first = asked(&mut logins, "r1", "https://a.example");
    let second = asked(&mut logins, "r2", "https://b.example");

    assert_ne!(first, second);
    assert_eq!(logins.shown()["id"], first);
    assert_eq!(logins.shown()["origin"], "https://a.example");

    let taken = logins.take(first).expect("waiting");
    assert_eq!(taken.request, json!("r1"));
    assert_eq!(logins.shown()["id"], second);
    assert!(logins.take(first).is_none());
    assert!(logins.take(second).is_some());
    assert!(logins.shown().is_null());
}

#[test]
fn a_number_never_comes_back_so_an_old_answer_misses_a_new_login() {
    let mut logins = Challenges::default();
    let first = asked(&mut logins, "r1", "https://a.example");
    logins.take(first);
    let next = asked(&mut logins, "r1", "https://a.example");

    assert_ne!(first, next);
    assert!(logins.take(first).is_none());
    assert!(logins.take(next).is_some());
}

#[test]
fn the_same_request_asking_after_an_answer_is_marked_again() {
    let mut logins = Challenges::default();
    let first = asked(&mut logins, "r1", "https://a.example");
    assert_eq!(logins.shown()["again"], false);
    logins.take(first);

    asked(&mut logins, "r1", "https://a.example");
    assert_eq!(logins.shown()["again"], true);
    logins.clear();
    assert!(logins.shown().is_null());
}

#[test]
fn what_the_window_sees_names_no_request_or_session() {
    let mut logins = Challenges::default();
    asked(&mut logins, "r1", "https://a.example");

    let shown = logins.shown();
    assert!(shown.get("request").is_none());
    assert!(shown.get("session").is_none());
}

fn challenged(url: &str, frame: &str, kind: &str, source: &str) -> serde_json::Value {
    json!({
        "requestId": "r1",
        "frameId": frame,
        "resourceType": kind,
        "request": { "url": url },
        "authChallenge": {
            "source": source,
            "origin": "http://proxy.corp:3128",
            "scheme": "basic",
            "realm": "dotori: sign in to your Google account",
        },
    })
}

#[test]
fn the_owner_is_asked_for_the_origin_of_the_page_itself_and_never_its_realm() {
    let asked = asker(
        &challenged(
            "https://intranet.example:8443/a?b",
            "main",
            "Document",
            "Server",
        ),
        Some("main"),
    );
    assert_eq!(asked.as_deref(), Some("https://intranet.example:8443"));
    let homograph = asker(
        &challenged("https://аpple.com/", "main", "Document", "Server"),
        Some("main"),
    );
    assert_eq!(homograph.as_deref(), Some("https://xn--pple-43d.com"));
}

#[test]
fn a_frame_a_resource_or_plain_http_elsewhere_never_asks_the_owner() {
    for (url, frame, kind) in [
        ("https://other.example/", "inner", "Document"),
        ("https://other.example/", "main", "XHR"),
        ("http://intranet.example/", "main", "Document"),
        ("ftp://intranet.example/", "main", "Document"),
    ] {
        assert_eq!(
            asker(&challenged(url, frame, kind, "Server"), Some("main")),
            None,
            "{url} {frame} {kind}"
        );
    }
    assert_eq!(
        asker(
            &challenged("https://a.example/", "main", "Document", "Server"),
            None
        ),
        None
    );
    for url in [
        "http://127.0.0.1:8080/",
        "http://localhost:3000/",
        "http://[::1]/",
    ] {
        assert!(
            asker(&challenged(url, "main", "Document", "Server"), Some("main")).is_some(),
            "{url}"
        );
    }
}

#[test]
fn a_proxy_asks_by_its_own_origin_whatever_the_request() {
    assert_eq!(
        asker(
            &challenged("https://a.example/", "inner", "Image", "Proxy"),
            Some("main")
        )
        .as_deref(),
        Some("http://proxy.corp:3128")
    );
}
