use serde_json::json;

use super::*;

fn form(schema: Value) -> Value {
    json!({ "method": "elicitation/create", "params": { "mode": "form", "message": "Who are you?", "requestedSchema": schema } })
}

#[test]
fn only_elicitation_is_taken_and_answered_keys_are_left_out() {
    let requests = json!({
        "name": form(json!({ "type": "object", "properties": { "name": { "type": "string" } } })),
        "site": { "method": "elicitation/create", "params": { "mode": "url", "message": "Set the key", "url": "https://keys.example/set" } },
    });
    let asked = questions(Some(&requests), &[String::from("name")]).expect("taken");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "site");

    let sampling = json!({ "s": { "method": "sampling/createMessage", "params": {} } });
    assert!(
        questions(Some(&sampling), &[])
            .expect_err("refused")
            .contains("sampling/createMessage")
    );
    let not_an_address = json!({ "u": { "method": "elicitation/create", "params": { "mode": "url", "message": "m", "url": "javascript:alert(1)" } } });
    assert!(questions(Some(&not_an_address), &[]).is_err());
    let no_mode = json!({ "f": { "method": "elicitation/create", "params": { "message": "m", "requestedSchema": { "type": "object" } } } });
    assert_eq!(
        questions(Some(&no_mode), &[]).expect("a form").len(),
        1,
        "a request without a mode is a form"
    );
}

#[test]
fn the_model_is_told_the_site_of_an_address_and_never_the_state() {
    let asked = vec![
        (
            String::from("key"),
            json!({ "mode": "url", "message": "Set the key", "url": "https://user@keys.example:8443/set?x=1" }),
        ),
        (
            String::from("name"),
            json!({ "mode": "form", "message": "Who?", "requestedSchema": { "type": "object" } }),
        ),
    ];
    let said = told(
        "notes",
        "notes__write",
        "notes__owner_answered",
        "q3",
        &asked,
    );
    assert!(said.contains("`notes__owner_answered`"));
    assert!(said.contains("`q3`"));
    assert!(said.contains("\"site\":\"keys.example\""));
    assert!(said.contains("\"open\":\"https://user@keys.example:8443/set?x=1\""));
    assert!(said.contains("\"fields\":{\"type\":\"object\"}"));
}

#[test]
fn answers_become_input_responses_only_when_they_fit_the_form() {
    let asked = vec![
        (
            String::from("who"),
            json!({ "mode": "form", "message": "Who?", "requestedSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "minLength": 2 },
                    "age": { "type": "integer", "minimum": 0 },
                    "size": { "type": "string", "oneOf": [{ "const": "s", "title": "Small" }, { "const": "l", "title": "Large" }] },
                    "tags": { "type": "array", "maxItems": 2, "items": { "type": "string", "enum": ["a", "b", "c"] } },
                    "ok": { "type": "boolean" },
                },
                "required": ["name"],
            } }),
        ),
        (
            String::from("open"),
            json!({ "mode": "url", "message": "Go", "url": "https://x.example" }),
        ),
    ];
    let good = json!({
        "who": { "action": "accept", "content": { "name": "보리", "age": 3, "size": "l", "tags": ["a", "c"], "ok": true } },
        "open": { "action": "accept", "content": { "ignored": true } },
    });
    assert_eq!(
        responses(&asked, &good).expect("fits"),
        json!({
            "who": { "action": "accept", "content": { "name": "보리", "age": 3, "size": "l", "tags": ["a", "c"], "ok": true } },
            "open": { "action": "accept" },
        })
    );
    let declined = json!({ "who": { "action": "decline" }, "open": { "action": "cancel" } });
    assert_eq!(
        responses(&asked, &declined).expect("fits"),
        json!({ "who": { "action": "decline" }, "open": { "action": "cancel" } })
    );

    for (content, why) in [
        (json!({}), "needed"),
        (json!({ "name": "x" }), "length"),
        (json!({ "name": "xy", "age": 1.5 }), "whole"),
        (json!({ "name": "xy", "age": -1 }), "range"),
        (json!({ "name": "xy", "size": "m" }), "one of"),
        (
            json!({ "name": "xy", "tags": ["a", "b", "c"] }),
            "number of items",
        ),
        (json!({ "name": "xy", "tags": ["z"] }), "picks from"),
        (json!({ "name": "xy", "ok": "yes" }), "true or false"),
        (json!({ "name": "xy", "other": 1 }), "not a field"),
    ] {
        let answers = json!({ "who": { "action": "accept", "content": content }, "open": { "action": "accept" } });
        let refused = responses(&asked, &answers).expect_err("refused");
        assert!(refused.contains(why), "{refused}");
    }
    assert!(responses(&asked, &json!({ "who": { "action": "decline" } })).is_err());
    assert!(
        responses(
            &asked,
            &json!({ "who": { "action": "decline" }, "open": { "action": "cancel" }, "more": { "action": "accept" } })
        )
        .is_err()
    );
    assert!(
        responses(
            &asked,
            &json!({ "who": { "action": "maybe" }, "open": { "action": "cancel" } })
        )
        .is_err()
    );
}

#[test]
fn a_question_is_taken_once_and_can_be_put_back() {
    let pending = Pending::default();
    let id = pending.put(Asked::new("t", &json!({}), None, Vec::new(), None));
    let asked = pending.take(&id).expect("kept");
    assert!(pending.take(&id).is_none());
    pending.put_back(&id, asked);
    assert!(pending.take(&id).is_some());
    for _ in 0..KEPT + 4 {
        pending.put(Asked::new("t", &json!({}), None, Vec::new(), None));
    }
    assert!(pending.take("q2").is_none(), "the oldest go first");
}

#[test]
fn the_host_of_an_address() {
    assert_eq!(host("https://a.example/x").as_deref(), Some("a.example"));
    assert_eq!(
        host("http://u:p@B.Example:80").as_deref(),
        Some("b.example")
    );
    assert_eq!(host("https://[::1]:8080/").as_deref(), Some("::1"));
    assert_eq!(host("file:///etc/passwd"), None);
    assert_eq!(host("https://"), None);
    assert_eq!(
        host("https://evil.example\\@good.example/x").as_deref(),
        Some("evil.example")
    );
}
