use super::*;

const NOW: Doing = Doing {
    waits_since: None,
    works: false,
};
const WORKING: Doing = Doing {
    waits_since: None,
    works: true,
};

fn waiting(ago: u64) -> Doing {
    NOW.with(Some(Duration::from_secs(ago)), false)
}

fn shown(current: Option<&str>, desk: Doing, laptop: Doing) -> Option<String> {
    let browsers = [
        (String::from("desk"), desk),
        (String::from("laptop"), laptop),
    ];
    picked(current, &browsers, Some(String::from("desk")))
}

#[test]
fn the_browser_that_waited_for_the_owner_longest_is_shown() {
    assert_eq!(
        shown(Some("desk"), WORKING, waiting(1)).as_deref(),
        Some("laptop")
    );
    assert_eq!(
        shown(Some("laptop"), waiting(9), waiting(1)).as_deref(),
        Some("desk")
    );
}

#[test]
fn a_browser_shown_stays_until_only_another_works() {
    assert_eq!(
        shown(Some("laptop"), WORKING, WORKING).as_deref(),
        Some("laptop")
    );
    assert_eq!(shown(Some("laptop"), NOW, NOW).as_deref(), Some("laptop"));
    assert_eq!(shown(Some("laptop"), WORKING, NOW).as_deref(), Some("desk"));
}

#[test]
fn without_one_shown_before_or_with_its_pc_gone_the_one_at_home_is() {
    assert_eq!(shown(None, NOW, NOW).as_deref(), Some("desk"));
    assert_eq!(shown(Some("gone"), NOW, NOW).as_deref(), Some("desk"));
}

#[test]
fn a_wait_told_again_keeps_when_it_began() {
    let began = waiting(5);
    assert_eq!(began.with(Some(Duration::ZERO), false), began);
    assert_eq!(began.with(None, false), NOW);
}

#[test]
fn a_card_an_ask_or_the_owner_at_the_page_makes_a_browser_wait() {
    let browsers = Browsers::new();
    let own = || *browsers.own.lock().expect("unpoisoned");
    for state in [
        json!({ "mode": "agent", "card": { "id": 1 } }),
        json!({ "mode": "idle", "asked": "log in" }),
        json!({ "mode": "idle", "login": { "id": 1 } }),
        json!({ "mode": "owner" }),
        json!({ "mode": "waiting" }),
    ] {
        browsers.does(&state);
        assert!(own().waits_since.is_some(), "{state}");
        browsers.does(&json!({ "mode": "idle", "card": null, "asked": null }));
        assert_eq!(own(), NOW);
    }
    browsers.does(&json!({ "mode": "agent" }));
    assert_eq!(own(), WORKING);
}
