use serde_json::json;

use super::*;

#[test]
fn every_kind_reads_back_from_its_own_line() {
    for &kind in ScreenLine::ALL {
        let line = kind.line(json!({ "id": 1 }));
        assert_eq!(line["kind"], kind.name());
        assert_eq!(line["id"], 1);
        assert_eq!(ScreenLine::of(&line), Some(kind));
    }
    assert_eq!(ScreenLine::of(&json!({ "kind": "watch" })), None);
    assert_eq!(ScreenLine::of(&json!({})), None);
}

#[test]
fn every_kind_has_a_name_of_its_own() {
    let names: std::collections::HashSet<&str> =
        ScreenLine::ALL.iter().map(|kind| kind.name()).collect();
    assert_eq!(names.len(), ScreenLine::ALL.len());
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "a screen line is a JSON object")]
fn a_line_is_built_only_from_an_object() {
    ScreenLine::Take.line(json!("take"));
}
