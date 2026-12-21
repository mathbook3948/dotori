use super::*;

#[test]
fn every_older_format_moves_to_this_one() {
    let formats = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/settings/store");

    dotori_connectors::versioned::frozen(&formats, SCHEMA, UPGRADES).expect("every format moves");
}

#[test]
fn a_connector_that_asked_every_time_still_does_after_the_move() {
    let folder = std::env::temp_dir().join(format!("dotori-settings-asks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("made");
    let path = folder.join("settings.sqlite3");
    let old = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/settings/store/1.sql"),
    )
    .expect("format 1");
    let made = Connection::open(&path).expect("made");
    made.execute_batch(&old).expect("schema");
    made.execute(
        "INSERT INTO parts (name, value) VALUES ('mcp', ?1)",
        [r#"[{"name":"a","url":"http://127.0.0.1:9/a","ask":true},{"name":"b","url":"http://127.0.0.1:9/b","ask":false},{"name":"c","url":"http://127.0.0.1:9/c"}]"#],
    )
    .expect("kept");
    made.pragma_update(None, "user_version", 1).expect("marked");
    drop(made);

    let opened = open(&path).expect("moved");
    let (settings, _) = read_timed(&opened).expect("read");

    assert_eq!(
        settings
            .mcp
            .iter()
            .map(|connector| (connector.name.as_str(), connector.ask))
            .collect::<Vec<_>>(),
        [
            ("a", super::super::Ask::Every),
            ("b", super::super::Ask::Never),
            ("c", super::super::Ask::Never)
        ]
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_agent_one_pc_chose_for_the_conversation_becomes_every_pcs_choice() {
    let folder =
        std::env::temp_dir().join(format!("dotori-settings-chat-agent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("made");
    let path = folder.join("settings.sqlite3");
    let old = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/settings/store/2.sql"),
    )
    .expect("format 2");
    let made = Connection::open(&path).expect("made");
    made.execute_batch(&old).expect("schema");
    made.execute(
        "INSERT INTO parts (name, value) VALUES ('sub_sessions', ?1)",
        [r#"{"providers":[{"id":"p1","label":"Work","kind":"claude-code"},{"id":"p2","label":"Home","kind":"codex"}],"chat":"p2"}"#],
    )
    .expect("kept");
    made.execute(
        "INSERT INTO part_times (name, changed_ms) VALUES ('sub_sessions', 1700000000000)",
        [],
    )
    .expect("timed");
    made.pragma_update(None, "user_version", 2).expect("marked");
    drop(made);

    let opened = open(&path).expect("moved");
    let (settings, times) = read_timed(&opened).expect("read");

    assert_eq!(settings.chat_agent, Some(super::super::RunnerKind::Codex));
    assert_eq!(
        settings
            .sub_sessions
            .map(|sessions| sessions.providers.len()),
        Some(2)
    );
    assert_eq!(
        times.get("chat_agent"),
        Some(&1_700_000_000_000),
        "the choice keeps the time it was made, so the latest choice of any PC wins"
    );
    let _ = std::fs::remove_dir_all(&folder);
}
