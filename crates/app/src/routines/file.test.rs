use serde_json::json;

use super::*;

const HAND_WRITTEN: &str = r#"// Tells me when the price drops.
const meta = {
  name: 'Price watch',
  description: "Below 70,000 won", // a note
  schedule: { every_minutes: 10, between: ['09:00', '15:30'], days: ['mon', 'tue', 'wed', 'thu', 'fri',], },
  task: 'Tell me the price and what changed.',
  deliver_to: "telegram",
};

async function check({ fetch, state }) {
  const meta = "not this one";
  return undefined;
}
"#;

#[test]
fn a_hand_written_meta_reads_like_javascript() {
    let parsed = parse(HAND_WRITTEN).expect("read");

    assert_eq!(parsed.meta.name, "Price watch");
    assert_eq!(parsed.meta.description, "Below 70,000 won");
    assert_eq!(parsed.meta.task, "Tell me the price and what changed.");
    assert_eq!(parsed.meta.deliver_to, Deliver::Telegram);
    assert!(parsed.meta.enabled);
    assert!(parsed.checks);
    assert_eq!(parsed.meta.schedule.every_minutes(), Some(10));
}

#[test]
fn a_file_written_reads_back_the_same() {
    let meta = Meta::parse(&json!({
        "name": "아침 브리핑",
        "schedule": { "at": ["08:00", "12:30"], "days": ["mon", "fri"] },
        "task": "오늘 일정 알려줘",
        "deliver_to": "slack",
        "enabled": false,
    }))
    .expect("meta");

    let plain = write(&meta, None);
    let parsed = parse(&plain).expect("read");
    assert_eq!(parsed.meta, meta);
    assert!(!parsed.checks);

    let checked = write(&meta, Some("async function check() { return 1; }"));
    let parsed = parse(&checked).expect("read");
    assert_eq!(parsed.meta, meta);
    assert!(parsed.checks);
}

#[test]
fn a_new_meta_keeps_the_rest_of_the_file() {
    let mut meta = parse(HAND_WRITTEN).expect("read").meta;
    meta.enabled = false;

    let changed = with_meta(HAND_WRITTEN, &meta).expect("changed");

    assert!(changed.starts_with("// Tells me when the price drops.\nconst meta = {"));
    assert!(changed.ends_with(
        "async function check({ fetch, state }) {\n  const meta = \"not this one\";\n  return undefined;\n}\n"
    ));
    assert!(!parse(&changed).expect("read").meta.enabled);
}

#[test]
fn what_is_wrong_with_a_file_is_said() {
    let wrong = |source: &str| parse(source).expect_err("refused");

    assert!(wrong("function check() {}").contains("const meta"));
    assert!(wrong("const meta = { name: 'a', task: 'b' };").contains("`schedule` is required"));
    assert!(
        wrong("const meta = { name: 'a', task: 'b', schedule: { at: '25:00' } };")
            .contains("not a time")
    );
    assert!(
        wrong("const meta = { name: 'a', task: 'b', schedule: { at: '08:00' }, colour: 1 };")
            .contains("`colour` is not a field")
    );
    assert!(
        wrong(
            "const meta = { name: 'a', task: 'b', schedule: { at: '08:00' }, deliver_to: 'fax' };"
        )
        .contains("chat, telegram, discord or slack")
    );
    assert!(wrong("const meta = { name: 'a', task: ").contains("`meta` on line 1"));
    assert!(wrong(&"x".repeat(MAX_FILE + 1)).contains("larger"));
}

#[test]
fn a_meta_nested_too_deep_is_refused() {
    let deep = format!("const meta = {}1{};", "[".repeat(40), "]".repeat(40));

    assert!(parse(&deep).is_err());
}

#[test]
fn a_file_name_comes_from_the_name() {
    assert_eq!(key_for("Morning brief"), "morning-brief");
    assert_eq!(key_for("아침 브리핑!"), "아침-브리핑");
    assert_eq!(key_for("  ../../etc  "), "etc");
    assert_eq!(key_for("!!!"), "routine");
    assert!(key_for(&"long ".repeat(30)).chars().count() <= 40);
}

fn with_tools(tools: Value) -> Result<Meta, String> {
    Meta::parse(&json!({
        "name": "desk",
        "schedule": { "every_minutes": 5 },
        "task": "look",
        "tools": tools,
    }))
}

#[test]
fn the_tools_a_check_lists_are_deduped_and_sorted_and_read_back() {
    let meta = with_tools(json!([
        "screenshot_desktop",
        " read_desktop ",
        "read_desktop",
        "github__list_issues"
    ]))
    .expect("meta");
    assert_eq!(
        meta.tool_names,
        ["github__list_issues", "read_desktop", "screenshot_desktop"]
    );

    let parsed = parse(&write(&meta, Some("async function check() {}"))).expect("read");
    assert_eq!(parsed.meta, meta);
    assert!(
        Meta::parse(&json!({ "name": "a", "task": "b", "schedule": { "at": "08:00" } }))
            .expect("meta")
            .tool_names
            .is_empty()
    );
    assert!(
        !Meta::parse(&json!({ "name": "a", "task": "b", "schedule": { "at": "08:00" } }))
            .expect("meta")
            .to_json()
            .as_object()
            .expect("object")
            .contains_key("tools"),
        "a routine without tools writes no list"
    );
}

#[test]
fn a_list_of_tools_that_is_too_long_or_names_no_tool_is_refused() {
    let many: Vec<String> = (0..13).map(|n| format!("read_thing{n}")).collect();
    assert!(
        with_tools(json!(many))
            .expect_err("too many")
            .contains("at most"),
    );
    assert!(
        with_tools(json!(["Read Desktop"]))
            .expect_err("not a name")
            .contains("not the name of a tool")
    );
    assert!(
        with_tools(json!([1]))
            .expect_err("not text")
            .contains("tool's name")
    );
    assert!(with_tools(json!("read_desktop")).is_err());
}

#[test]
fn a_routine_waits_with_one_repeated_read_and_nothing_else() {
    let meta = json!({
        "name": "답장",
        "schedule": { "every_minutes": 30 },
        "task": "답장 오면 알려 줘",
        "watch": {
            "tool": "read_page",
            "input": { "url": "https://mail.example.com/t/1" },
            "waits_for": "a new mail from Kim",
        },
    });
    let read = Meta::parse(&meta).expect("a routine");
    let file = write(&read, None);
    let parsed = parse(&file).expect("read back");
    assert_eq!(parsed.meta, read);
    assert!(parsed.checks, "it looks before it wakes the model");

    let with = |key: &str, value: Value| {
        let mut other = meta.clone();
        other[key] = value;
        Meta::parse(&other)
    };
    for (key, value) in [
        ("tools", json!(["read_page"])),
        ("hosts", json!(["mail.example.com"])),
        ("schedule", json!({ "date": "2099-01-01", "at": "08:00" })),
        ("watch", json!({ "tool": "read_page", "input": {} })),
        (
            "watch",
            json!({ "tool": "read_page", "input": "x", "waits_for": "a" }),
        ),
        (
            "watch",
            json!({ "tool": "a b", "input": {}, "waits_for": "a" }),
        ),
    ] {
        assert!(with(key, value.clone()).is_err(), "{key}: {value}");
    }
    let both = write(&read, Some("async function check() {}"));
    assert!(parse(&both).expect_err("refused").contains("not both"));
}
