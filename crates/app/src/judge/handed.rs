//! A job handed to a sub-session, as the call the judge reads. The conversation keeps a job apart
//! from the other calls, so it is written back here, both for the job under review and for the
//! ones before it. Every part of a job is named here, shown or left out for a reason, so a part
//! that is added later cannot be missing unseen.

use std::collections::HashMap;

use dotori_core::message::Attachment;
use dotori_core::sub_session::DELEGATE;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use serde_json::Value;
use serde_json::json;

/// The files of one reply as the assistant named them. What it hands on is a copy on the PC that
/// takes it, whose path tells nothing of where the file came from.
#[derive(Clone, Debug, Default)]
pub(crate) struct Brought {
    named: HashMap<String, Value>,
    jobs: HashMap<String, Vec<Value>>,
}

impl Brought {
    /// The file the assistant named at `path` of `pc` is now the one at `now`.
    pub(crate) fn came(&mut self, now: &str, path: &str, pc: Option<&str>) {
        self.named.insert(now.to_owned(), named(path, pc));
    }

    /// `files` go to the job `id`.
    pub(crate) fn go_to(&mut self, id: &str, files: &[Attachment]) {
        self.jobs.insert(id.to_owned(), self.shown(files));
    }

    /// `files` as the assistant named them.
    pub(crate) fn shown(&self, files: &[Attachment]) -> Vec<Value> {
        files
            .iter()
            .map(|file| match self.named.get(&file.path) {
                Some(named) => named.clone(),
                None => named(&file.path, file.pc.as_deref()),
            })
            .collect()
    }
}

fn named(path: &str, pc: Option<&str>) -> Value {
    match pc {
        Some(pc) => json!({ "path": path, "pc": pc }),
        None => json!({ "path": path }),
    }
}

/// The job `spec` as a call, with its provider as `provider` tells of it and its PC called
/// `runs_on`.
pub(super) fn call(
    spec: &SubSessionSpec,
    provider: Option<Value>,
    runs_on: Option<String>,
    brought: &Brought,
) -> ToolCall {
    let SubSessionSpec {
        id,
        title,
        brief,
        folder,
        provider: _,
        pc: _,
        job,
        session: _,
        topic: _,
        files,
    } = spec;
    let mut input = json!({
        "job": spec.card_id(),
        "continues": job.is_some(),
        "title": title,
        "brief": brief,
        "folder": folder,
        "provider": provider,
        "pc": runs_on,
    });
    let given = match brought.jobs.get(id) {
        Some(given) => given.clone(),
        None => brought.shown(files),
    };
    if !given.is_empty() {
        input["files"] = given.into();
    }
    ToolCall {
        id: ToolCallId::new(id.as_str()),
        name: String::from(DELEGATE),
        input: input.to_string(),
    }
}

#[cfg(test)]
#[path = "handed.test.rs"]
mod tests;
