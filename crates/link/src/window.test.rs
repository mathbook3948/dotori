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
fn a_window_reads_the_pcs_clock_where_the_backlog_ends_and_none_from_a_pc_before() {
    assert_eq!(
        serde_json::to_value(ToWindow::Live { at: 1700 }).expect("written"),
        json!({ "kind": "live", "at": 1700 })
    );
    assert_eq!(
        serde_json::from_value::<ToWindow>(json!({ "kind": "live" })).expect("read"),
        ToWindow::Live { at: 0 }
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

#[test]
fn a_settings_part_and_a_change_to_it_travel_in_the_words_a_phone_reads() {
    let shown = ToWindow::SettingsShown {
        page: SettingsPage {
            part: SettingsPart::General,
            title: String::from("General"),
            rows: vec![
                SettingsRow {
                    id: String::from("assistant"),
                    label: String::from("Name"),
                    under: None,
                    group: String::new(),
                    value: SettingsValue::Text {
                        text: String::from("Dotori"),
                        longest: 20,
                        lines: false,
                        blank: String::from("Study PC"),
                        digits: false,
                    },
                },
                SettingsRow {
                    id: String::from("general"),
                    label: String::from("General"),
                    under: None,
                    group: String::new(),
                    value: SettingsValue::Opens {
                        part: SettingsPart::Instructions,
                    },
                },
            ],
            empty: String::new(),
            note: None,
            late: false,
        },
    };

    assert_eq!(
        serde_json::to_value(&shown).expect("json"),
        json!({
            "kind": "settings_shown",
            "page": {
                "part": "general",
                "title": "General",
                "rows": [
                    {
                        "id": "assistant",
                        "label": "Name",
                        "value": {
                            "kind": "text",
                            "text": "Dotori",
                            "longest": 20,
                            "blank": "Study PC"
                        }
                    },
                    {
                        "id": "general",
                        "label": "General",
                        "value": { "kind": "opens", "part": "instructions" }
                    }
                ]
            }
        })
    );
    let set: FromWindow = serde_json::from_value(json!({
        "kind": "set_setting",
        "part": "general",
        "row": "assistant",
        "value": "밤톨"
    }))
    .expect("a change");
    assert_eq!(
        set,
        FromWindow::SetSetting {
            part: SettingsPart::General,
            row: String::from("assistant"),
            value: String::from("밤톨"),
            was: None,
        }
    );
}

#[test]
fn a_phone_and_a_pc_of_the_version_before_still_read_each_others_settings_and_persona() {
    let persona: Persona = serde_json::from_value(json!({
        "name": "도토리",
        "kind": "acorn",
        "texture": "plain",
        "body": "acorn",
        "top": "bark"
    }))
    .expect("a persona without a language");
    assert_eq!(persona.language, "");
    let page: SettingsPage = serde_json::from_value(json!({
        "part": "general",
        "title": "General",
        "rows": [{
            "id": "pc",
            "label": "This PC",
            "value": { "kind": "text", "text": "", "longest": 20 }
        }]
    }))
    .expect("a page without its empty words or a blank");
    assert_eq!(page.empty, "");
    assert!(matches!(
        &page.rows[0].value,
        SettingsValue::Text { blank, .. } if blank.is_empty()
    ));
}

#[test]
fn a_settings_row_from_before_groups_and_blank_choices_still_reads() {
    let row: SettingsRow = serde_json::from_value(json!({
        "id": "language",
        "label": "Language",
        "value": { "kind": "choice", "chosen": "ko", "options": [] }
    }))
    .expect("a row");

    assert_eq!(row.group, "");
    assert_eq!(
        row.value,
        SettingsValue::Choice {
            chosen: String::from("ko"),
            options: Vec::new(),
            blank: String::new(),
        }
    );
}
