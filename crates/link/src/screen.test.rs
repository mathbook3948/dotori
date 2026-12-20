use serde_json::json;

use super::*;

#[test]
fn every_kind_reads_back_from_its_own_line() {
    for kind in ScreenLine::ALL {
        let line = kind.line(json!({ "id": 1 }));
        assert_eq!(line["kind"], kind.name());
        assert_eq!(line["id"], 1);
        assert_eq!(ScreenLine::of(&line), Some(kind));
    }
    assert_eq!(ScreenLine::of(&json!({ "kind": "watch" })), None);
    assert_eq!(ScreenLine::of(&json!({})), None);
}
