use serde_json::json;

use super::*;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dotori-bound-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

fn session(site: &str, id: &str) -> Value {
    json!({
        "key": { "site": site, "id": id },
        "refreshUrl": format!("{site}/refresh"),
        "inclusionRules": { "origin": site, "includeSite": true, "urlRules": [] },
        "cookieCravings": [],
        "expiryDate": 4_102_444_800_i64,
        "allowedRefreshInitiators": [],
    })
}

#[test]
fn a_cookie_belongs_to_a_site_on_its_host_and_under_it_only() {
    let sites = Sites::from(["shop.test"]);

    assert!(sites.hold("shop.test"));
    assert!(sites.hold(".shop.test"));
    assert!(sites.hold("accounts.shop.test"));
    assert!(!sites.hold("notshop.test"));
    assert!(!sites.hold("test"));
    assert!(!sites.hold("shop.test.other.test"));
}

#[test]
fn sessions_told_later_add_to_the_ones_told_before() {
    let bound = Bound::default();
    bound.added(&json!({ "sessions": [session("https://shop.test", "a")] }));

    bound.added(&json!({ "sessions": [] }));
    bound.added(&json!({ "sessions": [session("https://other.test", "b")] }));

    assert_eq!(bound.sites(), Sites::from(["other.test", "shop.test"]));
}

#[test]
fn a_site_stays_bound_until_its_last_session_ends() {
    let bound = Bound::default();
    bound.happened(&json!({
        "eventId": "1", "site": "https://shop.test", "succeeded": true, "sessionId": "a",
        "creationEventDetails": { "fetchResult": "Success", "newSession": session("https://shop.test", "a") },
    }));
    bound.happened(&json!({
        "eventId": "2", "site": "https://shop.test", "succeeded": true, "sessionId": "b",
        "refreshEventDetails": {
            "refreshResult": "Refreshed", "wasFullyProactiveRefresh": false,
            "newSession": session("https://shop.test", "b"),
        },
    }));
    let ended = |id: &str| {
        json!({
            "eventId": "3", "site": "https://shop.test", "succeeded": true, "sessionId": id,
            "terminationEventDetails": { "deletionReason": "ServerRequested" },
        })
    };

    bound.happened(&ended("a"));
    assert_eq!(bound.sites(), Sites::from(["shop.test"]));

    bound.happened(&ended("b"));
    assert_eq!(bound.sites(), Sites::default());
}

#[test]
fn a_refresh_that_changed_no_session_and_a_failed_creation_bind_nothing() {
    let bound = Bound::default();

    bound.happened(&json!({
        "eventId": "1", "site": "https://shop.test", "succeeded": true, "sessionId": "a",
        "refreshEventDetails": { "refreshResult": "Refreshed", "wasFullyProactiveRefresh": true },
    }));
    bound.happened(&json!({
        "eventId": "2", "site": "https://shop.test", "succeeded": false,
        "creationEventDetails": { "fetchResult": "KeyError" },
    }));

    assert_eq!(bound.sites(), Sites::default());
}

#[test]
fn a_browser_that_starts_again_knows_its_bound_sites_before_it_tells_them() {
    let profile = folder("again");
    let before = Bound::default();
    before.open(&profile);
    before.added(&json!({ "sessions": [session("https://shop.test", "a")] }));

    let again = Bound::default();
    again.open(&profile);

    assert_eq!(again.sites(), Sites::from(["shop.test"]));
    let _ = std::fs::remove_dir_all(&profile);
}

#[test]
fn a_profile_opened_after_another_forgets_the_other_profiles_sites() {
    let (first, second) = (folder("first"), folder("second"));
    let bound = Bound::default();
    bound.open(&first);
    bound.added(&json!({ "sessions": [session("https://shop.test", "a")] }));

    bound.open(&second);

    assert_eq!(bound.sites(), Sites::default());
    for profile in [first, second] {
        let _ = std::fs::remove_dir_all(&profile);
    }
}

#[test]
fn sites_that_stayed_on_another_pc_stay_named_until_this_pc_has_cookies_for_them() {
    let profile = folder("stayed");
    let plain = json!({ "name": "sid", "value": "v", "domain": ".plain.test" });
    let google = json!({ "name": "sid", "value": "v", "domain": ".google.com" });

    let b = Bound::default();
    b.open(&profile);
    b.keep_stayed(&[String::from("google.com")], std::slice::from_ref(&plain));

    assert_eq!(
        b.stayed_for(std::slice::from_ref(&plain)),
        vec![String::from("google.com")],
        "a second PC without cookies for a stayed site keeps it in stayed for a third PC"
    );

    let restarted = Bound::default();
    restarted.open(&profile);
    assert_eq!(
        restarted.stayed_for(std::slice::from_ref(&plain)),
        vec![String::from("google.com")],
        "stayed sites survive a browser restart"
    );

    assert_eq!(
        restarted.stayed_for(&[plain, google]),
        Vec::<String>::new(),
        "once this PC holds non-bound cookies for the site it can share them"
    );
    let _ = std::fs::remove_dir_all(&profile);
}

#[test]
fn sites_in_reads_bound_sites_from_disk_without_starting_a_browser() {
    let profile = folder("disk");
    assert_eq!(sites_in(&profile).len(), 0);

    let bound = Bound::default();
    bound.open(&profile);
    bound.added(&json!({ "sessions": [session("https://google.com", "a")] }));

    assert_eq!(sites_in(&profile), Sites::from(["google.com"]));
    assert_eq!(sites_in(&profile).len(), 1);
    let _ = std::fs::remove_dir_all(&profile);
}
