use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_secret::Secret;
use serde_json::Value;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;

use super::Approver;
use super::PermissionAsk;
use super::acp;
use super::claude;
use super::cli::McpAddress;
use super::codex;
use super::rpc::Job;

/// What a fake agent says back to each message it reads.
pub(crate) type Answer = Box<dyn FnMut(&Value) -> Vec<Value> + Send>;

/// An approver that answers `allow` and keeps what it was asked.
pub(crate) struct Recorded {
    pub(crate) allow: bool,
    pub(crate) asked: Mutex<Vec<PermissionAsk>>,
}

impl Recorded {
    pub(crate) fn new(allow: bool) -> Self {
        Self {
            allow,
            asked: Mutex::new(Vec::new()),
        }
    }
}

impl Approver for Recorded {
    fn approve(&self, _spec: &SubSessionSpec, ask: PermissionAsk) -> BoxFuture<'_, bool> {
        self.asked.lock().expect("unpoisoned").push(ask);
        let allow = self.allow;
        Box::pin(async move { allow })
    }
}

/// The sub-session every fake conversation runs.
pub(crate) fn spec() -> SubSessionSpec {
    SubSessionSpec {
        title: String::from("Tidy"),
        brief: String::from("Tidy the folder."),
        folder: None,
        provider: None,
        pc: None,
    }
}

/// A made-up address of dotori's MCP server.
pub(crate) fn address() -> McpAddress {
    McpAddress {
        url: String::from("http://127.0.0.1:4000/mcp"),
        token: Secret::new(String::from("secret")),
    }
}

/// The method a message names, or nothing.
pub(crate) fn method(message: &Value) -> &str {
    message.get("method").and_then(Value::as_str).unwrap_or("")
}

/// The first message named `name` that dotori sent.
pub(crate) fn sent<'a>(heard: &'a [Value], name: &str) -> &'a Value {
    heard
        .iter()
        .find(|message| method(message) == name)
        .unwrap_or_else(|| panic!("no {name} in {heard:?}"))
}

/// The protocol a fake agent speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Protocol {
    Acp,
    Claude,
    Codex,
}

/// What one conversation is run with.
pub(crate) struct Setup<'a> {
    pub(crate) protocol: Protocol,
    pub(crate) approver: &'a dyn Approver,
    pub(crate) mcp: Option<&'a McpAddress>,
    pub(crate) model: Option<&'a str>,
    pub(crate) limit: Duration,
}

/// Runs a conversation with a fake agent that answers with `answer`, and gives the outcome and
/// every message dotori sent.
pub(crate) async fn talk(setup: Setup<'_>, mut answer: Answer) -> (SubSessionOutcome, Vec<Value>) {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let (ours_read, ours_write) = tokio::io::split(ours);
    let (theirs_read, mut theirs_write) = tokio::io::split(theirs);
    let heard = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&heard);
    let agent = tokio::spawn(async move {
        let mut lines = BufReader::new(theirs_read).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).expect("json");
            kept.lock().expect("unpoisoned").push(message.clone());
            for said in answer(&message) {
                let mut line = said.to_string();
                line.push('\n');
                if theirs_write.write_all(line.as_bytes()).await.is_err() {
                    return;
                }
            }
        }
    });
    let spec = spec();
    let folder = std::env::temp_dir();
    let job = Job {
        agent: "fake",
        spec: &spec,
        folder: &folder,
        mcp: setup.mcp,
        model: setup.model,
        system: "Be a sub-session.",
        approver: setup.approver,
        limit: setup.limit,
    };
    let reader = BufReader::new(ours_read);
    let answered = match setup.protocol {
        Protocol::Acp => acp::run(reader, ours_write, &job).await,
        Protocol::Claude => claude::run(reader, ours_write, &job).await,
        Protocol::Codex => codex::run(reader, ours_write, &job).await,
    };
    let outcome = job.outcome(answered);
    agent.abort();
    let heard = heard.lock().expect("unpoisoned").clone();
    (outcome, heard)
}
