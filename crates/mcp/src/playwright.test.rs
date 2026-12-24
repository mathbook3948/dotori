use super::*;

#[test]
fn keys_become_down_and_up_events() {
    let enter = key_events("Enter").expect("known");
    assert_eq!(enter[0]["type"], "keyDown");
    assert_eq!(enter[0]["text"], "\r");
    assert_eq!(enter[0]["windowsVirtualKeyCode"], 13);
    assert_eq!(enter[1]["type"], "keyUp");

    let select = key_events("Control+A").expect("known");
    assert_eq!(select[0]["type"], "rawKeyDown");
    assert_eq!(select[0]["modifiers"], 2);
    assert_eq!(select[0]["commands"], json!(["selectAll"]));

    let letter = key_events("x").expect("known");
    assert_eq!(letter[0]["text"], "x");
    assert_eq!(letter[0]["windowsVirtualKeyCode"], 88);

    assert!(key_events("Hyper+X").is_err());
    assert!(key_events("NotAKey").is_err());
}

#[test]
fn get_by_calls_become_locator_steps() {
    let name = Value::Regex(std::sync::Arc::new((
        String::from("sign in"),
        String::from("i"),
    )));
    let options = crate::script::value::from_json(&json!({ "exact": true }));
    let step = get_by("getByRole", &[Value::Str("button".into()), options]).expect("a step");
    assert_eq!(step, json!({ "role": "button", "exact": true }));
    let step = get_by("getByText", &[name]).expect("a step");
    assert_eq!(
        step,
        json!({ "text": { "regex": "sign in", "flags": "i" }, "exact": false })
    );
    assert_eq!(get_by("click", &[]), None);
}

#[test]
fn url_globs_match_the_whole_address() {
    assert!(glob(
        "https://mail.example.com/inbox",
        "https://mail.example.com/inbox"
    ));
    assert!(glob("**/inbox/**", "https://mail.example.com/inbox/42"));
    assert!(!glob("**/inbox/**", "https://mail.example.com/login"));
    assert!(glob(
        "https://mail.example.com/*",
        "https://mail.example.com/login"
    ));
    assert!(!glob(
        "https://mail.example.com/*",
        "https://mail.example.com/a/b"
    ));
    assert!(glob("**", "https://anything.example/"));
    assert!(!glob("https://a.example/", "https://a.example/x"));
}

#[test]
fn a_punctuation_key_is_not_pressed_as_an_editing_key() {
    let editing = [8, 9, 13, 27, 32, 33, 34, 35, 36, 37, 38, 39, 40, 45, 46];
    for key in "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~".chars() {
        let events = key_events(&key.to_string()).expect("known");
        let code = events[0]["windowsVirtualKeyCode"].as_i64().expect("a code");
        assert!(!editing.contains(&code), "{key} is pressed as {code}");
        assert_eq!(events[0]["text"], key.to_string());
    }
    let dot = key_events(".").expect("known");
    assert_eq!(dot[0]["windowsVirtualKeyCode"], 190);
    let dollar = key_events("$").expect("known");
    assert_eq!(dollar[0]["windowsVirtualKeyCode"], 52);
    let letter = key_events("x").expect("known");
    assert_eq!(letter[0]["windowsVirtualKeyCode"], 88);
}

#[test]
fn a_condition_may_make_every_call_that_reads_and_none_that_acts() {
    let page = Native {
        kind: "page",
        data: Json::Null,
    };
    let found = Native {
        kind: "locator",
        data: json!([]),
    };
    let text = [Value::Str("Done".into())];

    for method in ["url", "title", "content", "getByText", "isVisible"] {
        assert!(reads(&page, method, &text), "page.{method}");
    }
    for method in [
        "count",
        "first",
        "filter",
        "textContent",
        "isHidden",
        "getAttribute",
    ] {
        assert!(reads(&found, method, &text), "locator.{method}");
    }
    for method in [
        "goto",
        "reload",
        "click",
        "fill",
        "evaluate",
        "waitForTimeout",
        "close",
    ] {
        assert!(!reads(&page, method, &text), "page.{method}");
    }
    for method in [
        "click",
        "fill",
        "press",
        "evaluate",
        "evaluateAll",
        "check",
        "waitFor",
    ] {
        assert!(!reads(&found, method, &text), "locator.{method}");
    }
    for kind in ["keyboard", "mouse"] {
        let device = Native {
            kind,
            data: Json::Null,
        };
        assert!(!reads(&device, "press", &text), "{kind}.press");
    }
}
