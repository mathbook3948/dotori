//! What a sub-session's coding agent asks leave for waits for the owner on a card, as a delegated
//! job does. The card shows in the windows of the PC that runs the main session, where the owner
//! talks to dotori; a sub-session on another PC asks that PC, and asks again when the main session
//! moves. A card whose sub-session ended lapses.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_connectors::sub_session::Approver;
use dotori_connectors::sub_session::PermissionAsk;
use dotori_connectors::tool::basic::PURPOSE;
use dotori_core::BoxFuture;
use dotori_core::sub_session::SubSessionSpec;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use tokio::time;

use crate::confirm::Asking;
use crate::main_session::Linked;

/// The name a sub-session's request for leave goes by on its card.
pub(crate) const SUB_SESSION_ASK: &str = "sub_session_permission";
const ASK: &str = "permit_ask";
const ANSWER: &str = "permit_answer";
const DROP: &str = "permit_drop";
const LOOK_AGAIN: Duration = Duration::from_secs(2);

struct Bound {
    asking: Arc<Asking>,
    linked: Option<Linked>,
}

/// The sub-sessions' requests for leave that wait for the owner.
#[derive(Default)]
pub(crate) struct Permits {
    bound: OnceLock<Bound>,
    shown: Arc<Mutex<HashMap<(String, u64), AbortHandle>>>,
    sent: Mutex<HashMap<u64, oneshot::Sender<bool>>>,
}

impl Permits {
    /// Shows cards through `asking`, and reaches the other PCs through `linked`. Until then every
    /// request is refused.
    pub(crate) fn bind(&self, asking: Arc<Asking>, linked: Option<Linked>) {
        let _ = self.bound.set(Bound { asking, linked });
    }

    /// Takes a message from another PC about a sub-session's request for leave, and says whether
    /// `heard` was one.
    pub(crate) fn hear(&self, heard: &Heard) -> bool {
        let message = &heard.message;
        let kind = message.get("kind").and_then(Value::as_str);
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            return false;
        };
        match kind {
            Some(ASK) => {
                let input = message.get("input").and_then(Value::as_str).unwrap_or("{}");
                self.show_for(heard.public_key.clone(), id, input.to_owned());
                true
            }
            Some(ANSWER) => {
                let ok = message.get("ok").and_then(Value::as_bool).unwrap_or(false);
                if let Some(answer) = self.lock_sent().remove(&id) {
                    let _ = answer.send(ok);
                }
                true
            }
            Some(DROP) => {
                let shown = lock(&self.shown).remove(&(heard.public_key.clone(), id));
                if let Some(shown) = shown {
                    shown.abort();
                }
                true
            }
            _ => false,
        }
    }

    fn show_for(&self, pc: String, id: u64, input: String) {
        let Some(bound) = self.bound.get() else {
            return;
        };
        let asking = Arc::clone(&bound.asking);
        let hub = bound.linked.as_ref().map(|linked| Arc::clone(&linked.hub));
        let shown = Arc::clone(&self.shown);
        let key = (pc, id);
        let mut held = lock(&self.shown);
        if held.contains_key(&key) {
            return;
        }
        let task = tokio::spawn({
            let key = key.clone();
            async move {
                let ok = asking.allowed(None, SUB_SESSION_ASK, input).await;
                lock(&shown).remove(&key);
                if let Some(hub) = hub {
                    hub.send(&key.0, json!({ "kind": ANSWER, "id": key.1, "ok": ok }));
                }
            }
        });
        held.insert(key, task.abort_handle());
    }

    async fn ask(&self, spec: &SubSessionSpec, ask: PermissionAsk) -> bool {
        let Some(bound) = self.bound.get() else {
            return false;
        };
        let input = card_input(spec, &ask);
        let Some(linked) = bound.linked.as_ref().filter(|linked| !linked.runs_main()) else {
            return bound.asking.allowed(None, SUB_SESSION_ASK, input).await;
        };
        let id = bound.asking.next_id();
        let (answer, answered) = oneshot::channel();
        self.lock_sent().insert(id, answer);
        let sent = Sent {
            permits: self,
            linked,
            id,
            to: Mutex::new(None),
        };
        let mut answered = std::pin::pin!(answered);
        loop {
            if let Some(main) = linked.main_pc() {
                sent.offer(&main, &input);
            }
            tokio::select! {
                ok = &mut answered => return ok.unwrap_or(false),
                () = time::sleep(LOOK_AGAIN) => {}
            }
        }
    }

    fn lock_sent(&self) -> std::sync::MutexGuard<'_, HashMap<u64, oneshot::Sender<bool>>> {
        lock(&self.sent)
    }
}

impl Approver for Permits {
    fn approve(&self, spec: &SubSessionSpec, ask: PermissionAsk) -> BoxFuture<'_, bool> {
        let spec = spec.clone();
        Box::pin(async move { self.ask(&spec, ask).await })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Sent<'a> {
    permits: &'a Permits,
    linked: &'a Linked,
    id: u64,
    to: Mutex<Option<String>>,
}

impl Sent<'_> {
    fn offer(&self, main: &str, input: &str) {
        let mut to = lock(&self.to);
        if to.as_deref() == Some(main) {
            return;
        }
        let hub = &self.linked.hub;
        if !hub.send(main, json!({ "kind": ASK, "id": self.id, "input": input })) {
            return;
        }
        if let Some(before) = to.replace(main.to_owned()) {
            hub.send(&before, json!({ "kind": DROP, "id": self.id }));
        }
    }
}

impl Drop for Sent<'_> {
    fn drop(&mut self) {
        self.permits.lock_sent().remove(&self.id);
        let to = lock(&self.to).take();
        if let Some(to) = to {
            self.linked
                .hub
                .send(&to, json!({ "kind": DROP, "id": self.id }));
        }
    }
}

fn card_input(spec: &SubSessionSpec, ask: &PermissionAsk) -> String {
    let mut fields = Map::new();
    fields.insert(String::from("job"), Value::from(spec.title.clone()));
    fields.insert(String::from(PURPOSE), Value::from(ask.title.clone()));
    match &ask.input {
        Some(Value::Object(input)) => {
            if let Some(command) = input.get("command").filter(|it| !it.is_null()) {
                fields.insert(String::from("command"), command.clone());
            } else {
                fields.insert(String::from("details"), Value::Object(input.clone()));
            }
        }
        Some(Value::Null) | None => {}
        Some(other) => {
            fields.insert(String::from("details"), other.clone());
        }
    }
    if !ask.paths.is_empty() {
        fields.insert(String::from("paths"), json!(ask.paths));
    }
    Value::Object(fields).to_string()
}

#[cfg(test)]
#[path = "permits.test.rs"]
mod tests;
