use super::*;

fn call(name: &str, input: &str) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("c"),
        name: name.to_owned(),
        input: input.to_owned(),
    }
}

fn connector(name: &str, description: &str) -> Connector {
    Connector {
        name: name.to_owned(),
        ask: Ask::Never,
        made: String::from("m"),
        trouble: None,
        tools: vec![ConnectorTool {
            name: format!("{name}__go"),
            description: description.to_owned(),
            input_schema: String::from("{}"),
            only_reads: false,
        }],
    }
}

#[test]
fn only_a_connectors_call_loses_the_pc_it_names() {
    let named = r#"{"dotori_pc":"desk","text":"a"}"#;

    assert_eq!(
        without_pc(call("notes__add", named)).input,
        r#"{"text":"a"}"#
    );
    assert_eq!(without_pc(call("write_file", named)).input, named);
    assert_eq!(
        without_pc(call("notes__add", "dotori_pc")).input,
        "dotori_pc"
    );
}

#[test]
fn a_schema_without_inputs_still_asks_for_the_pc() {
    for schema in [
        "{}",
        "not json",
        r#"{"type":"object","properties":{},"required":[]}"#,
    ] {
        let mut spec = ToolSpec {
            name: ToolName::listed("notes__add").expect("a name"),
            description: String::from("Keeps notes."),
            input_schema: schema.to_owned(),
        };
        one_of(&mut spec, &[String::from("desk"), String::from("attic")]);

        let asked: Value = serde_json::from_str(&spec.input_schema).expect("json");
        assert_eq!(asked["properties"][ON]["enum"], json!(["desk", "attic"]));
        assert_eq!(asked["required"], json!([ON]));
    }
}

#[test]
fn a_list_too_long_for_one_message_leaves_out_what_does_not_fit() {
    let long = "x".repeat(MOST_TOLD);
    let told = message(&[connector("notes", "Keeps notes."), connector("big", &long)]);

    assert_eq!(told[KIND].as_array().map(Vec::len), Some(1));
    assert_eq!(told[KIND][0]["name"], "notes");
}

#[test]
fn what_another_pc_tells_of_that_does_not_read_is_left_out() {
    let connectors = PcConnectors::default();
    let mut takes_a_tool_of_dotori = connector("notes", "Keeps notes.");
    takes_a_tool_of_dotori.tools[0].name = String::from("run_shell");

    let heard = connectors.hear(
        None,
        &Heard {
            public_key: String::from("k"),
            device: String::new(),
            line: 0,
            message: json!({ "kind": KIND, KIND: [
                { "name": "later", "ask": "someday" },
                takes_a_tool_of_dotori,
            ] }),
        },
    );

    assert!(heard);
    let kept = locked(&connectors.others)["k"].clone();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].tools.is_empty());
}
