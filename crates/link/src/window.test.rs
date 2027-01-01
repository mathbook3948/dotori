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
            settled: String::from("asked"),
            rows: vec![AskRow {
                label: String::from("to"),
                value: String::from("mina"),
                code: false,
                part: Some(AskPart::Lead),
            }],
            cut: false,
            answerable: true,
            pc: Some(String::from("work")),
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
                "settled": "asked",
                "rows": [{ "label": "to", "value": "mina", "part": "lead" }],
                "cut": false,
                "answerable": true,
                "pc": "work",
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
            about: String::new(),
            rows: vec![
                SettingsRow {
                    id: String::from("assistant"),
                    label: String::from("Name"),
                    under: None,
                    group: String::new(),
                    group_about: String::new(),
                    hint: Vec::new(),
                    status: None,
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
                    group_about: String::new(),
                    hint: Vec::new(),
                    status: None,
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
            longest: None,
        }
    );
}

#[test]
fn connector_commands_round_trip_and_redact_secrets_in_debug() {
    let add = FromWindow::AddConnector {
        preset: Some(String::from("github")),
        name: String::from("github"),
        by_program: false,
        address: String::from("https://api.githubcopilot.com/mcp/"),
        program: String::new(),
        args: String::new(),
        token: Secret::new(String::from("ghp-super-secret-token")),
        ask: String::from("auto"),
        client_id: String::new(),
        client_secret: Secret::default(),
        signs_in: false,
    };
    let debug_add = format!("{add:?}");
    assert!(!debug_add.contains("ghp-super-secret-token"), "{debug_add}");
    let round_add: FromWindow =
        serde_json::from_value(serde_json::to_value(&add).expect("add json")).expect("add back");
    assert_eq!(round_add, add);

    let change = FromWindow::ChangeConnector {
        was: String::from("notion"),
        name: String::from("my-notion"),
        by_program: false,
        address: String::from("https://mcp.notion.com/mcp"),
        program: String::new(),
        args: String::new(),
        token: Secret::new(String::from("tok-secret-value")),
        client_id: String::from("cid-1"),
        client_secret: Secret::new(String::from("csec-secret-value")),
        ask: String::from("changes"),
        signs_in: false,
    };
    let debug_change = format!("{change:?}");
    assert!(!debug_change.contains("tok-secret-value"), "{debug_change}");
    assert!(
        !debug_change.contains("csec-secret-value"),
        "{debug_change}"
    );
    let round_change: FromWindow =
        serde_json::from_value(serde_json::to_value(&change).expect("change json"))
            .expect("change back");
    assert_eq!(round_change, change);

    for cmd in [
        FromWindow::Connectors,
        FromWindow::RemoveConnector {
            name: String::from("github"),
        },
        FromWindow::SetScriptConnectorAsk {
            name: String::from("gmail"),
            ask: String::from("every"),
        },
        FromWindow::RemoveScriptConnector {
            name: String::from("gmail"),
        },
        FromWindow::ConnectorLogin {
            step: LoginStep::Back {
                address: Secret::new(String::from("http://127.0.0.1:1/callback?code=c")),
            },
        },
    ] {
        let json = serde_json::to_value(&cmd).expect("cmd json");
        let back: FromWindow = serde_json::from_value(json).expect("cmd back");
        assert_eq!(back, cmd);
    }

    let minimal_add: FromWindow = serde_json::from_value(json!({
        "kind": "add_connector",
        "name": "local",
        "ask": "never"
    }))
    .expect("minimal add");
    assert_eq!(
        minimal_add,
        FromWindow::AddConnector {
            preset: None,
            name: String::from("local"),
            by_program: false,
            address: String::new(),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            ask: String::from("never"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        }
    );
}

#[test]
fn connectors_listed_round_trips_with_all_item_kinds_and_notes() {
    let listed = ToWindow::ConnectorsListed {
        list: ConnectorList {
            items: vec![
                ConnectorItem::Mcp {
                    id: String::from("mcp:github"),
                    name: String::from("github"),
                    location: String::from("https://api.githubcopilot.com/mcp/"),
                    by_program: false,
                    address: String::from("https://api.githubcopilot.com/mcp/"),
                    program: String::new(),
                    args: String::new(),
                    multi_part: false,
                    has_token: true,
                    asks_token: true,
                    token_page: Some(String::from("https://github.com/settings/tokens")),
                    client_id: String::new(),
                    has_client_secret: false,
                    has_login: false,
                    ask: String::from("auto"),
                    ask_label: String::from("Automatic"),
                    icon: Some(String::from("connector:github")),
                    status: Some(ConnectorStatus {
                        tone: ConnectorTone::Warn,
                        text: String::from("Sign in to use its tools."),
                        needs_login: true,
                    }),
                },
                ConnectorItem::Script {
                    id: String::from("script:gmail"),
                    name: String::from("gmail"),
                    description: String::from("Gmail IMAP"),
                    hosts: String::from("imap.gmail.com"),
                    ask: String::from("changes"),
                    ask_label: String::from("Data changes"),
                    status: Some(ConnectorStatus {
                        tone: ConnectorTone::Danger,
                        text: String::from("Conflict"),
                        needs_login: false,
                    }),
                },
                ConnectorItem::Broken {
                    id: String::from("broken:bad"),
                    name: String::from("bad"),
                    status: String::from("Broken"),
                },
            ],
            presets: vec![
                ConnectorPreset {
                    id: String::from("notion"),
                    title: String::from("Notion"),
                    about: String::from("Pages"),
                    address: String::from("https://mcp.notion.com/mcp"),
                    ask: String::from("auto"),
                    pc_only: true,
                    token_page: None,
                },
                ConnectorPreset {
                    id: String::from("context7"),
                    title: String::from("Context7"),
                    about: String::from("Docs"),
                    address: String::from("https://mcp.context7.com/mcp"),
                    ask: String::from("never"),
                    pc_only: false,
                    token_page: Some(String::from("https://context7.com/dashboard")),
                },
            ],
            mcp_asks: vec![SettingsOption {
                id: String::from("auto"),
                label: String::from("Automatic"),
                ..SettingsOption::default()
            }],
            script_asks: vec![SettingsOption {
                id: String::from("every"),
                label: String::from("Everything"),
                ..SettingsOption::default()
            }],
            empty: String::from("No connectors yet."),
            no_match: String::from("No matches"),
            note: Some(ConnectorNote {
                item: Some(String::from("add")),
                field: Some(ConnectorField::Token),
                text: String::from("Token required"),
            }),
            login: Some(Box::new(ConnectorLogin {
                item: String::from("mcp:github"),
                going: true,
                said: String::from("Finish signing in"),
                url: String::from("https://example.com/authorize"),
                ..ConnectorLogin::default()
            })),
            late: true,
        },
    };

    let value = serde_json::to_value(&listed).expect("listed json");
    assert_eq!(value["kind"], "connectors_listed");
    assert_eq!(value["list"]["items"][0]["kind"], "mcp");
    assert_eq!(value["list"]["items"][1]["kind"], "script");
    assert_eq!(value["list"]["items"][2]["kind"], "broken");
    assert!(
        value["list"]["items"][1]["status"]
            .get("needs_login")
            .is_none()
    );
    assert!(value["list"]["presets"][1].get("pc_only").is_none());

    let back: ToWindow = serde_json::from_value(value).expect("listed back");
    assert_eq!(back, listed);
}

#[test]
fn an_unanswered_ask_travels_in_the_words_a_phone_reads() {
    for (page, line) in [
        (
            AskedPage::Settings {
                part: SettingsPart::General,
            },
            r#"{"kind":"unanswered","page":"settings","part":"general"}"#,
        ),
        (AskedPage::Vault, r#"{"kind":"unanswered","page":"vault"}"#),
        (
            AskedPage::Connectors,
            r#"{"kind":"unanswered","page":"connectors"}"#,
        ),
    ] {
        let said = ToWindow::Unanswered { page };
        assert_eq!(serde_json::to_string(&said).expect("json"), line);
        assert_eq!(serde_json::from_str::<ToWindow>(line).expect("read"), said);
    }
}
