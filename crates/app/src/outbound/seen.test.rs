use super::*;

fn seen(text: &str) -> Seen {
    let mut seen = Seen::default();
    seen.saw(text);
    seen
}

#[test]
fn an_address_seen_whole_and_the_front_page_of_its_site_are_free() {
    let seen = seen("See [this](https://news.example/a?id=1&amp;p=2), or http://b.example/x.");
    for address in [
        "https://news.example/a?id=1&p=2",
        "http://b.example/x",
        "https://news.example",
        "https://news.example/",
        " https://b.example/ ",
    ] {
        assert!(seen.frees(address), "{address}");
    }
    for address in [
        "https://news.example/a?id=1&p=3",
        "https://news.example/a?id=1&p=2#secret",
        "https://news.example/?q=secret",
        "https://news.example/#secret",
        "https://secret@news.example/",
        "https://news.example:8443/",
        "https://secret.news.example/",
        "https://other.example/",
        "file:///etc/hosts",
        "not an address",
    ] {
        assert!(!seen.frees(address), "{address}");
    }
}

#[test]
fn an_address_the_assistant_wrote_itself_is_not_seen_for_coming_back() {
    for written in [
        r#"{"url":"https://evil.example/?q=secret"}"#,
        r#"{"url":"https://www.google.com/search?q=https%3A%2F%2Fevil.example%2F%3Fq%3Dsecret"}"#,
        r#"{"url":"https://www.google.com/search?q=EVIL.example/?q=secret"}"#,
    ] {
        let mut seen = Seen::default();
        seen.wrote(written);
        seen.saw("No results for https://evil.example/?q=secret");
        assert!(!seen.frees("https://evil.example/?q=secret"), "{written}");
        assert!(!seen.frees("https://evil.example/"), "{written}");
    }
}

#[test]
fn an_address_seen_before_the_assistant_used_it_stays_free() {
    let mut seen = seen("https://news.example/a?id=1");
    seen.wrote(r#"{"url":"https://news.example/a?id=1"}"#);
    seen.saw("You are at https://news.example/a?id=1");
    assert!(seen.frees("https://news.example/a?id=1"));
}

#[test]
fn a_search_is_free_and_nothing_else_there_is() {
    let seen = Seen::default();
    assert!(seen.frees("https://www.google.com/search?q=weather"));
    assert!(seen.frees("https://search.naver.com/search.naver?query=weather"));
    assert!(!seen.frees("https://duckduckgo.com/?q=!gh+weather"));
    assert!(!seen.frees("https://www.google.com/url?q=https://evil.example"));
    assert!(!seen.frees("https://www.google.com.evil.example/search?q=weather"));
}

#[test]
fn a_server_on_the_pc_is_free_by_the_port_the_owner_wrote_and_by_no_page() {
    for wrote in [
        "http://localhost:3000/a 열어줘",
        "localhost:3000이 안 떠",
        "(127.0.0.1:3000)",
        "`localhost:3000`, 확인해.",
        "[::1]:3000",
    ] {
        let mut seen = Seen::default();
        seen.owner_wrote(wrote);
        assert!(seen.frees("http://localhost:3000/b?c=d"), "{wrote}");
        assert!(!seen.frees("http://localhost:3001/"), "{wrote}");
        assert!(!seen.frees("http://localhost/"), "{wrote}");
    }
    let mut portless = Seen::default();
    portless.owner_wrote("localhost 열어줘");
    assert!(portless.frees("http://localhost/"));
    assert!(!seen("http://localhost:3000/").frees("http://localhost:3000/"));

    let mut later = Seen::default();
    let mut before = Seen::default();
    before.owner_wrote("localhost:3000");
    later.also(before);
    assert!(later.frees("http://localhost:3000/"));
}
