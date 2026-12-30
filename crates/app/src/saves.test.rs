use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use serde_json::Value;
use serde_json::json;

use super::as_known;
use super::known_as;
use super::told_apart;

fn told(name: &str, input: &str) -> (String, String) {
    let mut actions = [Action::UseTool(ToolCall {
        id: ToolCallId::new("c"),
        name: name.to_owned(),
        input: input.to_owned(),
    })];
    told_apart(&mut actions);
    let [Action::UseTool(call)] = actions else {
        panic!("still a call");
    };
    (call.name, call.input)
}

fn shown(name: &str, input: &Value) -> (String, Value) {
    let mut conversation = [Entry::Acted {
        actions: vec![Action::UseTool(ToolCall {
            id: ToolCallId::new("c"),
            name: name.to_owned(),
            input: input.to_string(),
        })],
        answered: 0,
        trace: None,
        more: false,
    }];
    as_known(&mut conversation);
    let [Entry::Acted { actions, .. }] = &conversation else {
        panic!("still a reply");
    };
    let [Action::UseTool(call)] = actions.as_slice() else {
        panic!("still a call");
    };
    (
        call.name.clone(),
        serde_json::from_str(&call.input).expect("JSON"),
    )
}

#[test]
fn a_save_is_an_edit_only_when_it_names_what_it_changes() {
    for (save, add, edit) in [
        ("save_routine", "add_routine", "edit_routine"),
        ("save_connector", "add_connector", "edit_connector"),
        ("save_skill", "add_skill", "edit_skill"),
    ] {
        for (input, name, became) in [
            (json!({ "name": "a" }), add, json!({ "name": "a" })),
            (
                json!({ "edit": "", "name": "a" }),
                add,
                json!({ "name": "a" }),
            ),
            (
                json!({ "edit": null, "name": "a" }),
                add,
                json!({ "name": "a" }),
            ),
            (
                json!({ "edit": "a", "x": 1 }),
                edit,
                json!({ "name": "a", "x": 1 }),
            ),
            (
                json!({ "edit": "a", "name": "a" }),
                edit,
                json!({ "name": "a" }),
            ),
            (
                json!({ "edit": "a", "name": "b" }),
                edit,
                json!({ "name": "a", "new_name": "b" }),
            ),
        ] {
            let (called, given) = told(save, &input.to_string());
            assert_eq!(called, name, "{input}");
            assert_eq!(
                serde_json::from_str::<Value>(&given).expect("JSON"),
                became,
                "{input}"
            );
        }
        assert_eq!(known_as(add), save);
        assert_eq!(known_as(edit), save);
    }
}

#[test]
fn an_input_that_is_not_json_and_every_other_tool_stay_as_they_came() {
    assert_eq!(
        told("save_routine", "{"),
        (String::from("add_routine"), String::from("{"))
    );
    let input = json!({ "edit": "a", "name": "b" }).to_string();
    for name in ["edit_routine", "edit_file", "notes__save_routine"] {
        assert_eq!(told(name, &input), (name.to_owned(), input.clone()));
    }
    assert_eq!(known_as("edit_file"), "edit_file");
}

#[test]
fn the_model_is_shown_its_call_as_it_made_it() {
    for input in [
        json!({ "name": "a", "task": "b" }),
        json!({ "edit": "a", "task": "b" }),
        json!({ "edit": "a", "name": "b" }),
    ] {
        let (name, given) = told("save_routine", &input.to_string());
        assert_eq!(
            shown(&name, &serde_json::from_str(&given).expect("JSON")),
            (String::from("save_routine"), input)
        );
    }
}
