use dotori_core::tool::ToolName;
use serde_json::json;

use dotori_connectors::tool::basic::READ_FILE;

use super::*;

fn spec(name: &str, properties: Value) -> ToolSpec {
    ToolSpec {
        name: ToolName::listed(name).expect("a name"),
        description: String::new(),
        input_schema: json!({ "type": "object", "properties": properties }).to_string(),
    }
}

#[test]
fn a_tool_that_forgets_which_pc_it_works_on_is_found() {
    let text = json!({ "type": "string" });
    let found = |name, properties| unplaced(&[spec(name, properties)]);

    let unlisted = found("read_folder", json!({})).expect("not listed");
    assert!(unlisted.contains("read_folder"), "{unlisted}");
    assert!(found(READ_FILE, json!({ "path": text })).is_some());
    assert!(found(FETCH_URL, json!({ "url": text, "path": text })).is_some());
    let bare = json!({ "files": { "type": "array", "items": text } });
    assert!(found(UPLOAD, bare).is_some());
    let nested = json!({ "files": { "type": "array", "items": {
        "type": "object", "properties": { "path": text }
    } } });
    assert!(found(topics::SAY, nested).is_some());
}

#[test]
fn a_tool_that_says_its_pc_passes() {
    let text = json!({ "type": "string" });
    let placed = json!({ "path": text, "pc": text });
    let files = json!({ "files": { "type": "array", "items": {
        "type": "object", "properties": placed
    } } });

    assert_eq!(
        unplaced(&[
            spec(READ_FILE, placed),
            spec(UPLOAD, files),
            spec("delegate", json!({ "folder": text })),
            spec("search_memory", json!({ "query": text })),
            spec("mail__send", json!({ "path": text })),
        ]),
        None
    );
}
