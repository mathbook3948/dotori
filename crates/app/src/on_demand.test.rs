use std::sync::Arc;

use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use serde_json::Value;
use serde_json::json;

use super::*;

struct Three;

impl Toolbox for Three {
    fn specs(&self) -> Vec<ToolSpec> {
        [routines::SAVE, "read_file", READ_DESKTOP]
            .map(|name| ToolSpec {
                name: ToolName::own(name),
                description: format!("About {name}."),
                input_schema: String::from(r#"{"type":"object"}"#),
            })
            .into()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::from(format!("ran {}", call.name))) })
    }
}

fn tools() -> OnDemand {
    OnDemand {
        rest: Arc::new(Three),
    }
}

fn call(name: &str, input: &Value) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("c"),
        name: name.to_owned(),
        input: input.to_string(),
    }
}

fn taken(name: &str, input: &Value) -> ToolCall {
    let mut actions = [Action::UseTool(call(name, input))];
    unwrapped(&mut actions);
    let [Action::UseTool(call)] = actions else {
        panic!("still a call");
    };
    call
}

#[test]
fn a_rare_tool_is_only_named_and_only_when_it_is_there() {
    let specs = tools().specs();
    let names: Vec<&str> = specs.iter().map(|spec| spec.name.as_str()).collect();
    assert_eq!(names, ["read_file", READ, CALL]);
    let told = &specs[1].description;
    assert!(told.contains("\n- save_routine: "), "{told}");
    assert!(told.contains("\n- read_desktop: "), "{told}");
    for gone in ["About save_routine", "remove_routine", "list_vault"] {
        assert!(!told.contains(gone), "{gone}: {told}");
    }
}

#[tokio::test]
async fn reading_a_tool_gives_what_it_does_and_what_it_takes() {
    let tools = tools();
    let read = |names: Value| tools.run(call(READ, &json!({ "names": names })));

    let told = read(json!(["save_routine", "add_routine", "read_desktop"]))
        .await
        .expect("told")
        .text;
    assert_eq!(told.matches("# save_routine").count(), 1, "{told}");
    assert!(
        told.contains("About read_desktop.\nInput, as JSON Schema: {\"type\":\"object\"}"),
        "{told}"
    );

    let next = |error: ToolError| error.next.expect("how to go on");
    let direct = next(read(json!(["read_file"])).await.expect_err("direct"));
    assert_eq!(direct, "Call `read_file` itself.");
    let gone = next(read(json!(["list_vault"])).await.expect_err("not here"));
    assert!(gone.contains("There is no `list_vault`"), "{gone}");
    assert!(read(json!([])).await.is_err());
}

#[test]
fn a_call_through_call_tool_is_a_call_to_the_tool_itself() {
    let input = json!({ "name": "아침", "task": "b" });
    for given in [
        json!({ "name": "save_routine", "input": input }),
        json!({ "name": "save_routine", "input": input.to_string() }),
    ] {
        assert_eq!(taken(CALL, &given), call("save_routine", &input));
    }
    assert_eq!(
        taken(CALL, &json!({ "name": "list_vault" })),
        call("list_vault", &json!({}))
    );
    assert_eq!(
        taken("save_routine", &input),
        call("save_routine", &input),
        "a tool called by its own name runs as well"
    );
}

#[tokio::test]
async fn a_call_that_fits_no_rare_tool_fails_and_says_how_to_go_on() {
    for (given, told) in [
        (
            json!({ "name": "read_file", "input": {} }),
            "Call `read_file` itself.",
        ),
        (
            json!({ "name": "say", "input": {} }),
            "There is no `say`. The description of read_tools names the tools it tells about.",
        ),
    ] {
        let left = taken(CALL, &given);
        assert_eq!(left, call(CALL, &given));
        let error = tools().run(left).await.expect_err("fails");
        assert_eq!(error.next.as_deref(), Some(told));
    }
    let given = json!({ "name": "save_routine", "input": 3 });
    let error = tools().run(taken(CALL, &given)).await.expect_err("fails");
    assert!(error.detail.contains("not an object"), "{error}");
}

#[test]
fn the_model_is_shown_its_earlier_call_the_way_it_makes_one() {
    let given = json!({ "name": "save_routine", "input": { "name": "a" } });
    let mut conversation = [Entry::Acted {
        actions: vec![
            Action::UseTool(taken(CALL, &given)),
            Action::UseTool(call("read_file", &json!({}))),
            Action::UseTool(ToolCall {
                input: String::from("{"),
                ..call("save_routine", &json!({}))
            }),
        ],
        answered: 0,
        trace: None,
        more: false,
    }];
    wrapped(&mut conversation);
    let [Entry::Acted { actions, .. }] = &conversation else {
        panic!("still a reply");
    };
    let [
        Action::UseTool(rare),
        Action::UseTool(direct),
        Action::UseTool(broken),
    ] = actions.as_slice()
    else {
        panic!("still three calls");
    };
    assert_eq!(rare.name, CALL);
    assert_eq!(
        serde_json::from_str::<Value>(&rare.input).expect("JSON"),
        given
    );
    assert_eq!(*direct, call("read_file", &json!({})));
    assert_eq!(
        *broken,
        call(CALL, &json!({ "name": "save_routine", "input": "{" }))
    );
}
