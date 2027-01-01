use dotori_core::tool::ToolCallId;
use dotori_mcp::Tool;
use dotori_mcp::ToolFuture;
use dotori_mcp::server::PATH;
use dotori_mcp::server::Server;
use std::sync::Arc;
use tokio::net::TcpListener;

use dotori_core::tool::ToolName;

use super::*;

struct Echo;

impl Tool for Echo {
    fn name(&self) -> ToolName {
        ToolName::own("run_echo")
    }

    fn description(&self) -> &str {
        "Says the text back."
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": { "text": { "type": "string" } } })
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move {
            match arguments.get("text").and_then(Value::as_str) {
                Some(text) => Ok(Given::from(text)),
                None => Err(String::from("no text")),
            }
        })
    }
}

async fn start() -> String {
    serve(Echo).await
}

async fn serve(tool: impl Tool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("address");
    tokio::spawn(
        Server::new(Secret::new(String::from("secret")), vec![Arc::new(tool)]).serve(listener),
    );
    format!("http://{address}{PATH}")
}

fn call(input: &str) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("t1"),
        name: String::from("run_echo"),
        input: input.to_owned(),
    }
}

#[tokio::test]
async fn the_servers_tools_become_specs_and_run() {
    let tools = McpTools::connect(start().await, Secret::new(String::from("secret")))
        .await
        .expect("connected");
    let specs = tools.specs();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "run_echo");
    assert_eq!(specs[0].description, "Says the text back.");
    let schema: Value = serde_json::from_str(&specs[0].input_schema).expect("json");
    assert_eq!(schema["type"], "object");

    assert_eq!(
        tools.run(call(r#"{"text":"안녕"}"#)).await.expect("ran"),
        ToolOutput::from("안녕")
    );
    assert_eq!(
        tools.run(call("{}")).await.expect_err("failed").detail,
        "no text"
    );
    assert!(tools.run(call("not json")).await.is_err());
}

struct Shows(Vec<PathBuf>);

impl Tool for Shows {
    fn name(&self) -> ToolName {
        ToolName::own("run_echo")
    }

    fn description(&self) -> &str {
        "Shows pictures."
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn call(&self, _arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move {
            Ok(Given {
                text: String::from("Taken."),
                pictures: self.0.clone(),
            })
        })
    }
}

#[tokio::test]
async fn a_tools_picture_reaches_the_model_and_a_lost_one_is_told_of_as_not_seen() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("made.png");
    image::DynamicImage::new_rgb8(2, 2)
        .save(&path)
        .expect("a picture");
    let gone = folder.path().join("gone.png");
    let url = serve(Shows(vec![path.clone(), gone.clone()])).await;
    let tools = McpTools::connect(url, Secret::new(String::from("secret")))
        .await
        .expect("connected");

    let ran = tools.run(call("{}")).await.expect("ran");

    assert_eq!(ran.text.trim_end(), "Taken.");
    assert_eq!(
        ran.attachments,
        [attachment::describe(&path).expect("there")]
    );
    assert_eq!(ran.next, Some(dotori_mcp::picture::unseen(&gone)));
}

#[tokio::test]
async fn a_wrong_token_fails_to_connect() {
    let refused = McpTools::connect(start().await, Secret::new(String::from("wrong")))
        .await
        .expect_err("refused");
    assert!(refused.contains("401"), "{refused}");
}

#[test]
fn a_streamed_answer_is_found_by_its_id() {
    let stream = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":7,\ndata: \"result\":{}}\n\n";
    assert_eq!(
        from_events(stream, 7),
        Some(json!({"jsonrpc":"2.0","id":7,"result":{}}))
    );
    let simple = "data: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"ok\":true}}\n\n";
    assert_eq!(from_events(simple, 7).expect("found")["result"]["ok"], true);
    assert!(from_events(simple, 8).is_none());
}
