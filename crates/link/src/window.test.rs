use serde_json::json;

use super::*;

#[test]
fn a_phone_reads_a_card_and_answers_it_in_these_words() {
    let asked = ToWindow::Ask {
        id: 7,
        tool: String::from("mail__send"),
        input: String::from("{}"),
        at: 5,
        face: Some(AskFace {
            title: String::from("asks"),
            rows: vec![AskRow {
                label: String::from("to"),
                value: String::from("mina"),
                code: false,
            }],
            cut: false,
            answerable: true,
        }),
    };

    assert_eq!(
        serde_json::to_value(&asked).expect("written"),
        json!({
            "kind": "ask",
            "id": 7,
            "tool": "mail__send",
            "input": "{}",
            "at": 5,
            "face": {
                "title": "asks",
                "rows": [{ "label": "to", "value": "mina" }],
                "cut": false,
                "answerable": true,
            },
        })
    );
    assert_eq!(
        serde_json::to_value(ToWindow::Decided { id: 7, ok: true }).expect("written"),
        json!({ "kind": "decided", "id": 7, "ok": true })
    );
    assert_eq!(
        serde_json::from_value::<FromWindow>(json!({ "kind": "decide", "id": 7, "ok": true }))
            .expect("read"),
        FromWindow::Decide {
            id: 7,
            ok: true,
            app_wide: false,
        }
    );
}

#[test]
fn a_card_from_a_window_that_words_it_itself_carries_no_face() {
    let written = serde_json::to_value(ToWindow::Ask {
        id: 1,
        tool: String::from("t"),
        input: String::from("{}"),
        at: 0,
        face: None,
    })
    .expect("written");
    assert!(written.get("face").is_none());
}
