use super::*;

fn hosts(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_held_value_goes_back_only_to_its_hosts() {
    let held = Held::new().expect("held");
    let token = held
        .hold(
            "todoist",
            "tok-123456",
            &hosts(&["api.todoist.com"]),
            Source::Vault,
        )
        .expect("held");
    assert!(token.starts_with("[secret:"), "{token}");
    assert!(!token.contains("tok-123456"));

    let header = format!("Bearer {token}");
    let filled = held
        .fill(&header, "api.todoist.com", MAX_HOLD_BYTES)
        .expect("filled");
    assert_eq!(filled.text, "Bearer tok-123456");
    assert!(filled.secret);
    let refused = held
        .fill(&header, "evil.example", MAX_HOLD_BYTES)
        .err()
        .expect("another host is refused");
    assert_eq!(
        refused,
        "`todoist` goes only to api.todoist.com, not to evil.example"
    );

    let plain = held
        .fill("no secret here", "evil.example", MAX_HOLD_BYTES)
        .expect("plain");
    assert_eq!(plain.text, "no secret here");
    assert!(!plain.secret);
}

#[test]
fn an_answer_that_carries_a_vault_value_stops_the_run_and_tells_nothing_elsewhere() {
    let held = Held::new().expect("held");
    let token = held
        .hold(
            "todoist",
            "tok 123/456",
            &hosts(&["api.todoist.com"]),
            Source::Vault,
        )
        .expect("held");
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
    let vault = held
        .hold(
            "shop",
            "pw-secret",
            &hosts(&["shop.example"]),
            Source::Vault,
        )
        .expect("held");
    let taken = held
        .hold(
            "access_token",
            "pw-secret",
            &hosts(&["shop.example"]),
            Source::Answer,
        )
        .expect("held");
    assert_ne!(vault, taken, "the same value held twice shows no link");
    let cookie = held
        .hold(
            "session",
            "sess-abcdef",
            &hosts(&["shop.example"]),
            Source::Answer,
        )
        .expect("held");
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
    let token = one
        .hold(
            "todoist",
            "tok-123456",
            &hosts(&["api.todoist.com"]),
            Source::Vault,
        )
        .expect("held");
    let filled = other
        .fill(&token, "api.todoist.com", MAX_HOLD_BYTES)
        .expect("filled");
    assert_eq!(filled.text, token);
    assert!(!filled.secret);

    let made_up = token.replace(":0]", ":7]");
    assert_eq!(
        one.fill(&made_up, "api.todoist.com", MAX_HOLD_BYTES)
            .expect("filled")
            .text,
        made_up
    );
}

#[test]
fn base64_of_a_held_value_is_held_for_the_hosts_both_share() {
    let held = Held::new().expect("held");
    let id = "me";
    let password = held
        .hold(
            "shop",
            "pw-secret",
            &hosts(&["shop.example", "API.SHOP.EXAMPLE"]),
            Source::Vault,
        )
        .expect("held");
    let key = held
        .hold(
            "shop api",
            "k-0000",
            &hosts(&["api.shop.example"]),
            Source::Vault,
        )
        .expect("held");

    let basic = held.base64(&format!("{id}:{password}")).expect("encoded");
    assert!(basic.starts_with("[secret:"), "{basic}");
    assert_eq!(
        held.fill(&basic, "shop.example", MAX_HOLD_BYTES)
            .expect("filled")
            .text,
        STANDARD.encode("me:pw-secret")
    );

    let both = held.base64(&format!("{password}{key}")).expect("encoded");
    assert!(held.fill(&both, "shop.example", MAX_HOLD_BYTES).is_err());
    assert_eq!(
        held.fill(&both, "api.shop.example", MAX_HOLD_BYTES)
            .expect("filled")
            .text,
        STANDARD.encode("pw-secretk-0000")
    );

    assert_eq!(
        held.base64("plain").expect("encoded"),
        STANDARD.encode("plain")
    );
    let elsewhere = held
        .hold("mail", "m-1111", &hosts(&["mail.example"]), Source::Vault)
        .expect("held");
    assert!(held.base64(&format!("{key}{elsewhere}")).is_err());
}

#[test]
fn hold_and_fill_enforce_size_and_count_bounds() {
    let held = Held::new().expect("held");
    let big = "a".repeat(MAX_HOLD_BYTES + 1);
    assert!(
        held.hold("big", &big, &hosts(&["api.example"]), Source::Vault)
            .is_err()
    );
    let token = held
        .hold(
            "tok",
            &"x".repeat(1024),
            &hosts(&["api.example"]),
            Source::Vault,
        )
        .expect("held");
    let bomb = token.repeat(100);
    assert!(held.fill(&bomb, "api.example", 8192).is_err());

    let many = Held::new().expect("held");
    for _ in 0..MAX_HOLDS {
        many.hold("k", "v", &hosts(&["api.example"]), Source::Vault)
            .expect("within limit");
    }
    assert!(
        many.hold("k", "v", &hosts(&["api.example"]), Source::Vault)
            .is_err()
    );
}

#[test]
fn a_value_is_taken_out_of_a_text_also_encoded_and_inside_what_was_encoded() {
    let value = "tulip&9/fern";
    for before in ["", "a", "ab", "mina:"] {
        let encoded = STANDARD.encode(format!("{before}{value} and more"));
        let shown = without(&format!("Basic {encoded}"), value);
        assert!(shown.contains("[secret]"), "{shown}");
    }
    assert_eq!(
        without("a tulip&9/fern b tulip%269%2Ffern", value),
        "a [secret] b [secret]"
    );
    assert_eq!(without("plain", ""), "plain");
}

#[test]
fn a_text_cut_inside_a_value_loses_the_rest_of_it() {
    assert_eq!(without_cut("fern and", "tulip-fern"), "[secret] and");
    assert_eq!(without_cut("n and", "tulip-fern"), "[secret] and");
    assert_eq!(without_cut("other", "tulip-fern"), "other");
}
