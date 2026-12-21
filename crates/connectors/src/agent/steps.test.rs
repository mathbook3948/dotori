use serde_json::json;

use super::*;

#[test]
fn claude_code_tools_read_as_steps_without_commands_or_folders() {
    let cases = [
        (
            "WebSearch",
            json!({ "query": "  weather\n in Seoul " }),
            Some(Step::Search(String::from("weather in Seoul"))),
        ),
        (
            "WebFetch",
            json!({ "url": "https://www.example.com/a?b=c" }),
            Some(Step::Open(String::from("example.com"))),
        ),
        (
            "Read",
            json!({ "file_path": "/home/me/project/src/main.rs" }),
            Some(Step::Read(String::from("main.rs"))),
        ),
        (
            "Edit",
            json!({ "file_path": "C:\\work\\notes.md" }),
            Some(Step::Change(String::from("notes.md"))),
        ),
        (
            "Bash",
            json!({ "command": "rm -rf /tmp/x" }),
            Some(Step::Run),
        ),
        ("Grep", json!({ "pattern": "fn main" }), Some(Step::Look)),
        ("TodoWrite", json!({ "todos": [] }), None),
        ("Task", json!({ "prompt": "go" }), Some(Step::Other)),
        (
            "mcp__dotori__fetch_url",
            json!({ "url": "https://news.example.org/today" }),
            Some(Step::Open(String::from("news.example.org"))),
        ),
        (
            "mcp__dotori__search_memory",
            json!({ "query": "birthday" }),
            Some(Step::Recall),
        ),
        ("mcp__dotori__read_page", json!({}), Some(Step::Browse)),
        (
            "mcp__dotori__read_document",
            json!({ "path": "/tmp/report.pdf" }),
            Some(Step::Read(String::from("report.pdf"))),
        ),
        (
            "mcp__other__fetch_url",
            json!({ "url": "https://a.example" }),
            Some(Step::Other),
        ),
    ];
    for (name, input, step) in cases {
        assert_eq!(of_claude(name, &input), step, "{name}");
    }
}

#[test]
fn a_step_never_carries_what_a_command_ran() {
    let step = of_claude("Bash", &json!({ "command": "echo secret-token" }));
    assert_eq!(step, Some(Step::Run));
    let step = of_codex(&json!({ "type": "commandExecution", "command": "echo secret-token" }));
    assert_eq!(step, Some(Step::Run));
    let step = of_acp(&json!({ "kind": "execute", "title": "echo secret-token" }));
    assert_eq!(step, Some(Step::Run));
}

#[test]
fn long_search_words_are_cut_short() {
    let long = "word ".repeat(40);
    let Some(Step::Search(words)) = of_claude("WebSearch", &json!({ "query": long })) else {
        panic!("a search");
    };
    assert_eq!(words.chars().count(), WORDS_LONGEST);
    assert!(words.ends_with('…'));
}

#[test]
fn codex_items_read_as_steps() {
    let cases = [
        (
            json!({ "type": "webSearch", "query": "exchange rate" }),
            Some(Step::Search(String::from("exchange rate"))),
        ),
        (
            json!({ "type": "fileChange", "changes": [{ "path": "/p/lib.rs", "kind": "update" }] }),
            Some(Step::Change(String::from("lib.rs"))),
        ),
        (
            json!({ "type": "mcpToolCall", "server": "dotori", "tool": "fetch_url", "arguments": { "url": "http://example.com" } }),
            Some(Step::Open(String::from("example.com"))),
        ),
        (json!({ "type": "reasoning" }), None),
        (json!({ "type": "agentMessage", "text": "hi" }), None),
        (json!({ "type": "imageView" }), Some(Step::Other)),
    ];
    for (item, step) in cases {
        assert_eq!(of_codex(&item), step, "{item}");
    }
}

#[test]
fn acp_tool_calls_read_as_steps_by_their_kind() {
    let cases = [
        (
            json!({ "kind": "read", "title": "Read", "locations": [{ "path": "/p/a.txt" }] }),
            Some(Step::Read(String::from("a.txt"))),
        ),
        (json!({ "kind": "read", "title": "List" }), Some(Step::Look)),
        (
            json!({ "kind": "edit", "rawInput": { "filePath": "/p/b.rs" } }),
            Some(Step::Change(String::from("b.rs"))),
        ),
        (
            json!({ "kind": "search", "title": "grep foo" }),
            Some(Step::Look),
        ),
        (
            json!({ "kind": "fetch", "rawInput": { "url": "https://www.site.example/x" } }),
            Some(Step::Open(String::from("site.example"))),
        ),
        (
            json!({ "kind": "fetch", "rawInput": { "query": "rust gpui" } }),
            Some(Step::Search(String::from("rust gpui"))),
        ),
        (json!({ "kind": "think" }), None),
        (
            json!({ "kind": "other", "title": "dotori_search_memory", "rawInput": { "query": "x" } }),
            Some(Step::Recall),
        ),
        (
            json!({ "kind": "other", "title": "dotori/fetch_url", "rawInput": { "url": "https://x.example" } }),
            Some(Step::Open(String::from("x.example"))),
        ),
        (json!({ "title": "something" }), Some(Step::Other)),
    ];
    for (call, step) in cases {
        assert_eq!(of_acp(&call), step, "{call}");
    }
}

#[test]
fn a_file_written_whole_reads_apart_from_one_changed() {
    let wrote = of_claude(
        "Write",
        &json!({ "file_path": "/w/new.md", "content": "x" }),
    );
    assert_eq!(wrote, Some(Step::Write(String::from("new.md"))));
    let added = of_codex(
        &json!({ "type": "fileChange", "changes": [{ "path": "/w/n.rs", "kind": "add" }] }),
    );
    assert_eq!(added, Some(Step::Write(String::from("n.rs"))));
}
