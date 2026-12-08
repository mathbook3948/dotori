use super::*;

fn hosts(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_held_value_goes_back_only_to_its_hosts() {
    let held = Held::new().expect("held");
    let token = held.hold(
        "todoist",
        "tok-123456",
        &hosts(&["api.todoist.com"]),
        Source::Vault,
    );
    assert!(token.starts_with("[secret:"), "{token}");
    assert!(!token.contains("tok-123456"));

    let header = format!("Bearer {token}");
    let filled = held.fill(&header, "api.todoist.com").expect("filled");
    assert_eq!(filled.text, "Bearer tok-123456");
    assert!(filled.secret);
    let refused = held
        .fill(&header, "evil.example")
        .err()
        .expect("another host is refused");
    assert_eq!(
        refused,
        "`todoist` goes only to api.todoist.com, not to evil.example"
    );

    let plain = held.fill("no secret here", "evil.example").expect("plain");
    assert_eq!(plain.text, "no secret here");
    assert!(!plain.secret);
}

#[test]
fn an_answer_that_carries_a_vault_value_stops_the_run_and_tells_nothing_elsewhere() {
    let held = Held::new().expect("held");
    let token = held.hold(
        "todoist",
        "tok 123/456",
        &hosts(&["api.todoist.com"]),
        Source::Vault,
    );
    for echoed in [
        "Bearer tok 123/456",
        r#"{"sent":"tok 123/456"}"#,
        "q=tok%20123%2F456",
        "q=tok%20123%2f456",
        &STANDARD.encode("tok 123/456"),
    ] {
        let refused = held
            .screen(echoed, "api.todoist.com")
            .expect_err("the run stops");
        assert!(refused.contains("`todoist`"), "{refused}");
    }
    let guesses = "guess:password1 guess:tok 123/456 guess:letmein";
    assert_eq!(
        held.screen(guesses, "evil.example").expect("shown"),
        guesses,
        "another host's answer is not looked at, so it cannot test a guess"
    );
    assert_eq!(held.masked("sent tok 123/456 to x"), "sent [secret] to x");
    assert!(!held.masked(&token).contains("tok"));
}

#[test]
fn a_value_from_an_answer_shows_as_its_placeholder_in_its_hosts_answers_only() {
    let held = Held::new().expect("held");
    let vault = held.hold(
        "shop",
        "pw-secret",
        &hosts(&["shop.example"]),
        Source::Vault,
    );
    let taken = held.hold(
        "access_token",
        "pw-secret",
        &hosts(&["shop.example"]),
        Source::Answer,
    );
    assert_ne!(vault, taken, "the same value held twice shows no link");
    let cookie = held.hold(
        "session",
        "sess-abcdef",
        &hosts(&["shop.example"]),
        Source::Answer,
    );
    assert_eq!(
        held.screen("you are sess-abcdef", "shop.example")
            .expect("shown"),
        format!("you are {cookie}")
    );
    assert_eq!(
        held.screen("you are sess-abcdef", "other.example")
            .expect("shown"),
        "you are sess-abcdef"
    );
}

#[test]
fn a_placeholder_from_another_run_or_a_made_up_one_stays_text() {
    let one = Held::new().expect("held");
    let other = Held::new().expect("held");
    let token = one.hold(
        "todoist",
        "tok-123456",
        &hosts(&["api.todoist.com"]),
        Source::Vault,
    );
    let filled = other.fill(&token, "api.todoist.com").expect("filled");
    assert_eq!(filled.text, token);
    assert!(!filled.secret);

    let made_up = token.replace(":0]", ":7]");
    assert_eq!(
        one.fill(&made_up, "api.todoist.com").expect("filled").text,
        made_up
    );
}

#[test]
fn base64_of_a_held_value_is_held_for_the_hosts_both_share() {
    let held = Held::new().expect("held");
    let id = "me";
    let password = held.hold(
        "shop",
        "pw-secret",
        &hosts(&["shop.example", "api.shop.example"]),
        Source::Vault,
    );
    let key = held.hold(
        "shop api",
        "k-0000",
        &hosts(&["api.shop.example"]),
        Source::Vault,
    );

    let basic = held.base64(&format!("{id}:{password}")).expect("encoded");
    assert!(basic.starts_with("[secret:"), "{basic}");
    assert_eq!(
        held.fill(&basic, "shop.example").expect("filled").text,
        STANDARD.encode("me:pw-secret")
    );

    let both = held.base64(&format!("{password}{key}")).expect("encoded");
    assert!(held.fill(&both, "shop.example").is_err());
    assert_eq!(
        held.fill(&both, "api.shop.example").expect("filled").text,
        STANDARD.encode("pw-secretk-0000")
    );

    assert_eq!(
        held.base64("plain").expect("encoded"),
        STANDARD.encode("plain")
    );
    let elsewhere = held.hold("mail", "m-1111", &hosts(&["mail.example"]), Source::Vault);
    assert!(held.base64(&format!("{key}{elsewhere}")).is_err());
}
