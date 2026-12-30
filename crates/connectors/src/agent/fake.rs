use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::sub_session::JobInbox;
use dotori_core::sub_session::Step;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_secret::Secret;
use serde_json::Value;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;

pub(crate) use super::Protocol;

use super::Asker;
use super::Job;
use super::McpAddress;
use super::Opening;
use super::PermissionAsk;

/// What a fake agent says back to each message it reads, with a [`pause`] where it is silent and
/// [`LEAVES`] where it ends.
pub(crate) type Answer = Box<dyn FnMut(&Value) -> Vec<Value> + Send>;

/// Has a fake agent say nothing for `minutes` before what it says next.
pub(crate) fn pause(minutes: u64) -> Value {
    Value::from(minutes)
}

/// Has a fake agent end.
pub(crate) const LEAVES: Value = Value::Null;

/// An approver that answers `allow` and keeps what it was asked.
pub(crate) struct Recorded {
    pub(crate) allow: bool,
    pub(crate) asked: Mutex<Vec<PermissionAsk>>,
    pub(crate) steps: Mutex<Vec<Step>>,
}

impl Recorded {
    pub(crate) fn new(allow: bool) -> Self {
        Self {
            allow,
            asked: Mutex::new(Vec::new()),
            steps: Mutex::new(Vec::new()),
        }
    }
}

impl Asker for Recorded {
    fn allow(&self, ask: PermissionAsk) -> BoxFuture<'_, bool> {
        self.asked.lock().expect("unpoisoned").push(ask);
        let allow = self.allow;
        Box::pin(async move { allow })
    }

    fn step(&self, step: Step) {
        self.steps.lock().expect("unpoisoned").push(step);
    }
}

/// A made-up address of dotori's MCP server.
pub(crate) fn address() -> McpAddress {
    McpAddress {
        url: String::from("http://127.0.0.1:4000/mcp"),
        token: Secret::new(String::from("secret")),
        tools: vec![String::from("read_page")],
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

/// What one conversation is run with.
pub(crate) struct Setup<'a> {
    pub(crate) protocol: Protocol,
    pub(crate) approver: &'a dyn Asker,
    pub(crate) mcp: Option<&'a McpAddress>,
    pub(crate) outbox: Option<&'a std::path::Path>,
    pub(crate) model: Option<&'a str>,
    pub(crate) silence: Duration,
    pub(crate) inbox: JobInbox,
}

/// Runs a conversation with a fake agent that answers with `answer`, and gives the outcome and
/// every message dotori sent.
pub(crate) async fn talk(setup: Setup<'_>, answer: Answer) -> (SubSessionOutcome, Vec<Value>) {
    let (reply, heard) = talk_reply(setup, None, answer).await;
    (reply.outcome, heard)
}

/// Runs a conversation with a fake agent identified as `kind`.
pub(crate) async fn talk_as(
    kind: super::CodingAgent,
    setup: Setup<'_>,
    answer: Answer,
) -> (SubSessionOutcome, Vec<Value>) {
    let (reply, heard) = talk_reply_as(kind, setup, None, answer).await;
    (reply.outcome, heard)
}

/// Runs a conversation with a fake agent with `skip_permissions` enabled.
pub(crate) async fn talk_skipping(
    kind: super::CodingAgent,
    setup: Setup<'_>,
    answer: Answer,
) -> (SubSessionOutcome, Vec<Value>) {
    let (reply, heard) = talk_reply_with(kind, setup, None, true, answer).await;
    (reply.outcome, heard)
}

/// Runs a fresh or resumed conversation with a fake agent and gives the full reply, including
/// any resumable session id, along with every message dotori sent.
pub(crate) async fn talk_reply(
    setup: Setup<'_>,
    resume: Option<&str>,
    answer: Answer,
) -> (dotori_core::sub_session::SubSessionReply, Vec<Value>) {
    let kind = match setup.protocol {
        Protocol::Acp => super::CodingAgent::Antigravity,
        Protocol::Claude => super::CodingAgent::ClaudeCode,
        Protocol::Codex => super::CodingAgent::Codex,
        Protocol::Pi => super::CodingAgent::Pi,
    };
    talk_reply_as(kind, setup, resume, answer).await
}

async fn talk_reply_as(
    kind: super::CodingAgent,
    setup: Setup<'_>,
    resume: Option<&str>,
    answer: Answer,
) -> (dotori_core::sub_session::SubSessionReply, Vec<Value>) {
    talk_reply_with(kind, setup, resume, false, answer).await
}

async fn talk_reply_with(
    kind: super::CodingAgent,
    setup: Setup<'_>,
    resume: Option<&str>,
    skip_permissions: bool,
    mut answer: Answer,
) -> (dotori_core::sub_session::SubSessionReply, Vec<Value>) {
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
                if said == LEAVES {
                    return;
                }
                if let Some(minutes) = said.as_u64() {
                    tokio::time::sleep(Duration::from_secs(minutes * 60)).await;
                    continue;
                }
                let mut line = said.to_string();
                line.push('\n');
                if theirs_write.write_all(line.as_bytes()).await.is_err() {
                    return;
                }
            }
        }
    });
    let folder = std::env::temp_dir();
    let job = Job {
        opening: Opening {
            agent: kind,
            folder: &folder,
            mcp: setup.mcp,
            mcp_in_settings: false,
            outbox: setup.outbox,
            model: setup.model,
            system: Some("Be a sub-session."),
            only: None,
            resume,
            auto_mode: true,
            skip_permissions,
        },
        brief: String::from("# Tidy\n\nTidy the folder."),
        asker: setup.approver,
        silence: setup.silence,
    };
    let reply = job
        .run(
            setup.protocol,
            BufReader::new(ours_read),
            ours_write,
            setup.inbox,
        )
        .await;
    agent.abort();
    let heard = heard.lock().expect("unpoisoned").clone();
    (reply, heard)
}
