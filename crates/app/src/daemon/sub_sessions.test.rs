use super::*;

#[test]
fn a_provider_is_chosen_by_id_or_the_first_one() {
    let provider = |id: &str, kind| Provider {
        id: id.to_owned(),
        label: String::from("Agent"),
        kind,
        command: None,
        model: None,
        account: None,
        skip_permissions: false,
    };
    let entries = vec![
        provider("claude-id", RunnerKind::ClaudeCode),
        provider("codex-id", RunnerKind::Codex),
    ];

    let first = Providers::entry_for(&entries, None).expect("the first one");
    let named = Providers::entry_for(&entries, Some("codex-id")).expect("the named one");
    let unknown = Providers::entry_for(&entries, Some("Codex")).expect_err("a label is no id");
    let none = Providers::entry_for(&[], None).expect_err("no provider");

    assert_eq!(first.id, "claude-id");
    assert_eq!(named.id, "codex-id");
    assert!(unknown.contains("list_providers"), "{unknown}");
    assert!(none.contains("no sub-session provider"), "{none}");
}
