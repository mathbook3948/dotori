//! A relayed tool call, with the questions the server asks the owner on the way and the
//! tasks it hands back to follow.

use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use dotori_core::tool::ToolName;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::Given;
use crate::Tool;
use crate::ToolFuture;

use super::ANSWER;
use super::Remote;
use super::Spec;
use super::asking;
use super::messages::Failure;
use super::messages::finished;
use super::messages::header_value;
use super::messages::mirrored_value;

const NAME: &str = "mcp-name";
const TASK_WAIT: Duration = Duration::from_secs(10 * 60);
const TASK_POLL: Duration = Duration::from_secs(2);
const TASK_POLL_FASTEST: Duration = Duration::from_millis(500);
const TASK_POLL_SLOWEST: Duration = Duration::from_secs(30);

pub(super) struct Relayed {
    pub(super) remote: Arc<Remote>,
    pub(super) at: usize,
}

impl Relayed {
    fn spec(&self) -> &Spec {
        &self.remote.specs[self.at]
    }
}

pub(super) struct Answering {
    pub(super) remote: Arc<Remote>,
    pub(super) name: ToolName,
    pub(super) description: String,
}

impl Tool for Answering {
    fn name(&self) -> ToolName {
        self.name.clone()
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "request": {
                    "type": "string",
                    "description": "The request id dotori gave when the server asked.",
                },
                "answers": {
                    "type": "object",
                    "description": "For each key the server asked: {\"action\": \"accept\", \"content\": {...}} with the owner's values, or {\"action\": \"decline\"} or {\"action\": \"cancel\"}.",
                    "additionalProperties": { "type": "object" },
                },
            },
            "required": ["request", "answers"],
        })
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move { self.remote.answered(&arguments).await })
    }
}

impl Tool for Relayed {
    fn name(&self) -> ToolName {
        self.spec().name.clone()
    }

    fn description(&self) -> &str {
        &self.spec().description
    }

    fn input_schema(&self) -> Value {
        self.spec().schema.clone()
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(self.remote.call(&self.spec().remote_name, arguments))
    }

    fn only_reads(&self) -> bool {
        self.spec().only_reads
    }
}

impl Remote {
    pub(super) async fn call(&self, remote_name: &str, arguments: Value) -> Result<Given, String> {
        self.call_round(remote_name, &arguments, None).await
    }

    async fn call_round(
        &self,
        remote_name: &str,
        arguments: &Value,
        answered: Option<(Value, Option<Value>)>,
    ) -> Result<Given, String> {
        let result = self
            .send_round(remote_name, arguments, answered)
            .await
            .map_err(|failure| failure.say("tools/call"))?;
        self.settle(remote_name, arguments, result).await
    }

    async fn send_round(
        &self,
        remote_name: &str,
        arguments: &Value,
        answered: Option<(Value, Option<Value>)>,
    ) -> Result<Value, Failure> {
        let mirrors = self
            .specs
            .iter()
            .find(|spec| spec.remote_name == remote_name)
            .map_or(&[][..], |spec| &spec.headers[..]);
        let mut params = json!({ "name": remote_name, "arguments": arguments });
        if let Some((responses, state)) = answered {
            params["inputResponses"] = responses;
            if let Some(state) = state {
                params["requestState"] = state;
            }
        }
        let mut headers = Vec::new();
        if self.speaks_modern_http().await {
            headers.push((String::from(NAME), header_value(remote_name)));
            for mirrored in mirrors {
                if let Some(value) = mirrored_value(arguments, &mirrored.path) {
                    headers.push((mirrored.header.clone(), value));
                }
            }
        }
        let first = self
            .request("tools/call", params.clone(), headers.clone())
            .await;
        match first {
            Err(Failure::Unsent(why)) => {
                self.open().await.map_err(|again| {
                    Failure::Unsent(format!("{why}; reconnecting failed: {}", again.why))
                })?;
                self.request("tools/call", params, headers).await
            }
            other => other,
        }
    }

    async fn settle(
        &self,
        remote_name: &str,
        arguments: &Value,
        result: Value,
    ) -> Result<Given, String> {
        match result.get("resultType").and_then(Value::as_str) {
            Some("input_required") => {
                let questions = asking::questions(result.get("inputRequests"), &[])?;
                Ok(self
                    .ask_owner(
                        remote_name,
                        arguments,
                        result.get("requestState").cloned(),
                        questions,
                        None,
                    )
                    .into())
            }
            Some("task") => self.follow(remote_name, arguments, result, &[]).await,
            _ => self.finished(result).await,
        }
    }

    async fn finished(&self, result: Value) -> Result<Given, String> {
        let work = self.work.clone();
        tokio::task::spawn_blocking(move || finished(&result, work.as_deref()))
            .await
            .map_err(|error| error.to_string())?
    }

    fn ask_owner(
        &self,
        remote_name: &str,
        arguments: &Value,
        state: Option<Value>,
        questions: Vec<asking::Question>,
        task: Option<String>,
    ) -> String {
        let tool = ToolName::relayed(&self.config.name, remote_name)
            .map(|name| name.to_string())
            .unwrap_or_default();
        let answer_tool = ToolName::relayed(&self.config.name, ANSWER.as_str())
            .map(|name| name.to_string())
            .unwrap_or_default();
        let id = self.pending.put(asking::Asked::new(
            remote_name,
            arguments,
            state,
            questions.clone(),
            task,
        ));
        asking::told(&self.config.name, &tool, &answer_tool, &id, &questions)
    }

    async fn follow(
        &self,
        remote_name: &str,
        arguments: &Value,
        first: Value,
        answered: &[String],
    ) -> Result<Given, String> {
        let Some(task_id) = first
            .get("taskId")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return Err(String::from(
                "tools/call: the server made a task without an id",
            ));
        };
        let headers = vec![(String::from(NAME), header_value(&task_id))];
        let started = Instant::now();
        let mut task = first;
        loop {
            match task
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("working")
            {
                "completed" => {
                    let result = task.get_mut("result").map(Value::take);
                    return self.finished(result.unwrap_or_default()).await;
                }
                "failed" => {
                    return Err(task
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("the server's task failed")
                        .to_owned());
                }
                "cancelled" => return Err(String::from("the server cancelled the task")),
                "input_required" => {
                    let open = asking::questions(task.get("inputRequests"), answered)?;
                    if !open.is_empty() {
                        return Ok(self
                            .ask_owner(remote_name, arguments, None, open, Some(task_id))
                            .into());
                    }
                }
                _ => {}
            }
            if started.elapsed() > TASK_WAIT {
                let _ = self
                    .request(
                        "tasks/cancel",
                        json!({ "taskId": task_id }),
                        headers.clone(),
                    )
                    .await;
                return Err(String::from(
                    "the server's task ran too long, so dotori cancelled it",
                ));
            }
            let every = task
                .get("pollIntervalMs")
                .and_then(Value::as_u64)
                .map_or(TASK_POLL, Duration::from_millis)
                .clamp(TASK_POLL_FASTEST, TASK_POLL_SLOWEST);
            time::sleep(every).await;
            task = self
                .request("tasks/get", json!({ "taskId": task_id }), headers.clone())
                .await
                .map_err(|failure| failure.say("tasks/get"))?;
        }
    }

    async fn answered(&self, arguments: &Value) -> Result<Given, String> {
        let id = arguments
            .get("request")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(asked) = self.pending.take(id) else {
            return Err(format!(
                "no question `{id}` waits; it was answered already or waited too long"
            ));
        };
        let answers = arguments.get("answers").cloned().unwrap_or(Value::Null);
        let responses = match asking::responses(&asked.questions, &answers) {
            Ok(responses) => responses,
            Err(why) => {
                self.pending.put_back(id, asked);
                return Err(why);
            }
        };
        let sent = match &asked.task {
            Some(task_id) => {
                let headers = vec![(String::from(NAME), header_value(task_id))];
                self.request(
                    "tasks/update",
                    json!({ "taskId": task_id, "inputResponses": responses }),
                    headers,
                )
                .await
                .map_err(|failure| (failure, "tasks/update"))
            }
            None => self
                .send_round(
                    &asked.remote_name,
                    &asked.arguments,
                    Some((responses, asked.state.clone())),
                )
                .await
                .map_err(|failure| (failure, "tools/call")),
        };
        let result = match sent {
            Ok(result) => result,
            Err((failure, method)) => {
                let why = failure.say(method);
                if !matches!(failure, Failure::Rpc { .. }) {
                    self.pending.put_back(id, asked);
                }
                return Err(why);
            }
        };
        match &asked.task {
            Some(task_id) => {
                let keys: Vec<String> =
                    asked.questions.iter().map(|(key, _)| key.clone()).collect();
                self.follow(
                    &asked.remote_name,
                    &asked.arguments,
                    json!({ "taskId": task_id, "status": "working" }),
                    &keys,
                )
                .await
            }
            None => {
                self.settle(&asked.remote_name, &asked.arguments, result)
                    .await
            }
        }
    }
}
