//! What a sub-session's coding agent asks leave for waits for the owner on a card, as a delegated
//! job does. The card shows in the windows of the PC that runs the main session, where the owner
//! talks to dotori; a sub-session on another PC asks that PC. Only the owner's answer ends the
//! wait: a card that lapses because the main session moved or started again is shown again where
//! the main session runs now, and the PC that runs it is asked again every few seconds, which
//! shows nothing new while its card still waits and gets the answer again once the owner gave
//! it. A request goes by a number drawn at random, so an answer kept for one is never taken for
//! another PC's or a later run's. A card whose sub-session ended lapses.

use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use dotori_connectors::agent::PermissionAsk;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::sub_session::Approver;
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
const OPEN_PER_PC: usize = 16;
const ANSWERS_KEPT: usize = 64;

struct Bound {
    asking: Arc<Asking>,
    linked: Option<Linked>,
    pc: String,
}

/// The sub-sessions' requests for leave that wait for the owner.
#[derive(Default)]
pub(crate) struct Permits {
    bound: OnceLock<Bound>,
    shown: Arc<Mutex<Shown>>,
    sent: Mutex<HashMap<u64, Waiting>>,
}

#[derive(Default)]
struct Shown {
    open: HashMap<(String, u64), AbortHandle>,
    answered: VecDeque<((String, u64), bool)>,
}

struct Waiting {
    to: Option<String>,
    answer: oneshot::Sender<bool>,
}

impl Permits {
    /// Shows cards through `asking`, and reaches the other PCs through `linked`. The cards of the
    /// sub-sessions here name this PC as `pc`. Until then every request is refused.
    pub(crate) fn bind(&self, asking: Arc<Asking>, linked: Option<Linked>, pc: String) {
        let _ = self.bound.set(Bound { asking, linked, pc });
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
                let on = message.get("pc").and_then(Value::as_str);
                self.show_for(
                    heard.public_key.clone(),
                    id,
                    input.to_owned(),
                    on.map(str::to_owned),
                );
                true
            }
            Some(ANSWER) => {
                let ok = message.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let mut sent = self.lock_sent();
                let asked = sent
                    .get(&id)
                    .is_some_and(|waiting| waiting.to.as_deref() == Some(&heard.public_key));
                if asked && let Some(waiting) = sent.remove(&id) {
                    let _ = waiting.answer.send(ok);
                }
                true
            }
            Some(DROP) => {
                let shown = lock(&self.shown)
                    .open
                    .remove(&(heard.public_key.clone(), id));
                if let Some(shown) = shown {
                    shown.abort();
                }
                true
            }
            _ => false,
        }
    }

    fn show_for(&self, pc: String, id: u64, input: String, on: Option<String>) {
        let Some(bound) = self.bound.get() else {
            return;
        };
        let asking = Arc::clone(&bound.asking);
        let hub = bound.linked.as_ref().map(|linked| Arc::clone(&linked.hub));
        let shown = Arc::clone(&self.shown);
        let key = (pc, id);
        let mut held = lock(&self.shown);
        if let Some((_, ok)) = held.answered.iter().find(|(answered, _)| *answered == key) {
            if let Some(hub) = &hub {
                hub.send(&key.0, json!({ "kind": ANSWER, "id": key.1, "ok": ok }));
            }
            return;
        }
        let open = held.open.keys().filter(|(from, _)| *from == key.0).count();
        if held.open.contains_key(&key) || open >= OPEN_PER_PC {
            return;
        }
        let task = tokio::spawn({
            let key = key.clone();
            async move {
                let ok = asking.answered(None, SUB_SESSION_ASK, input, on).await;
                {
                    let mut shown = lock(&shown);
                    shown.open.remove(&key);
                    if let Some(ok) = ok {
                        if shown.answered.len() == ANSWERS_KEPT {
                            shown.answered.pop_front();
                        }
                        shown.answered.push_back((key.clone(), ok));
                    }
                }
                if let (Some(hub), Some(ok)) = (hub, ok) {
                    hub.send(&key.0, json!({ "kind": ANSWER, "id": key.1, "ok": ok }));
                }
            }
        });
        held.open.insert(key, task.abort_handle());
    }

    async fn ask(&self, spec: &SubSessionSpec, ask: PermissionAsk) -> bool {
        let Some(bound) = self.bound.get() else {
            return false;
        };
        let input = card_input(spec, &ask);
        let here = || {
            let on = Some(bound.pc.clone());
            bound
                .asking
                .answered(None, SUB_SESSION_ASK, input.clone(), on)
        };
        let Some(linked) = bound.linked.as_ref() else {
            loop {
                if let Some(ok) = here().await {
                    return ok;
                }
            }
        };
        let id = uuid::Uuid::now_v7().as_u64_pair().1;
        let (answer, answered) = oneshot::channel();
        self.lock_sent().insert(id, Waiting { to: None, answer });
        let sent = Sent {
            permits: self,
            linked,
            id,
        };
        let mut answered = std::pin::pin!(answered);
        loop {
            if linked.runs_main() {
                sent.take_back();
                if let Some(ok) = here().await {
                    return ok;
                }
                continue;
            }
            if let Some(main) = linked.main_pc() {
                sent.offer(&main, &input, &bound.pc);
            }
            tokio::select! {
                ok = &mut answered => return ok.unwrap_or(false),
                () = time::sleep(LOOK_AGAIN) => {}
            }
        }
    }

    fn lock_sent(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Waiting>> {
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
}

impl Sent<'_> {
    fn offer(&self, main: &str, input: &str, pc: &str) {
        let mut sent = self.permits.lock_sent();
        let Some(waiting) = sent.get_mut(&self.id) else {
            return;
        };
        let hub = &self.linked.hub;
        let ask = json!({ "kind": ASK, "id": self.id, "input": input, "pc": pc });
        if !hub.send(main, ask) {
            return;
        }
        if let Some(before) = waiting.to.replace(main.to_owned())
            && before != main
        {
            hub.send(&before, json!({ "kind": DROP, "id": self.id }));
        }
    }

    fn take_back(&self) {
        let before = self
            .permits
            .lock_sent()
            .get_mut(&self.id)
            .and_then(|waiting| waiting.to.take());
        if let Some(before) = before {
            self.linked
                .hub
                .send(&before, json!({ "kind": DROP, "id": self.id }));
        }
    }
}

impl Drop for Sent<'_> {
    fn drop(&mut self) {
        let waiting = self.permits.lock_sent().remove(&self.id);
        if let Some(to) = waiting.and_then(|waiting| waiting.to) {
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
    let mut lifted_path: Option<String> = None;
    match &ask.input {
        Some(Value::Object(input)) => {
            let mut rest = input.clone();
            for ignored in ["description", "timeout", "seconds", "run_in_background"] {
                rest.remove(ignored);
            }
            if let Some(command) = rest.remove("command").filter(|it| !it.is_null()) {
                fields.insert(String::from("command"), command);
            }
            if let Some(path) = rest
                .remove("file_path")
                .or_else(|| rest.remove("path"))
                .filter(|it| !it.is_null())
            {
                lifted_path = path.as_str().map(str::to_owned);
                fields.insert(String::from("path"), path);
            }
            if let Some(folder) = rest
                .remove("cwd")
                .or_else(|| rest.remove("folder"))
                .filter(|it| !it.is_null())
            {
                fields.insert(String::from("folder"), folder);
            }
            if let Some(url) = rest.remove("url").filter(|it| !it.is_null()) {
                fields.insert(String::from("url"), url);
            }
            if let Some(content) = rest.remove("content").filter(|it| !it.is_null()) {
                fields.insert(String::from("content"), content);
            }
            if let Some(old) = rest
                .remove("old_string")
                .or_else(|| rest.remove("old"))
                .filter(|it| !it.is_null())
            {
                fields.insert(String::from("old"), old);
            }
            if let Some(new) = rest
                .remove("new_string")
                .or_else(|| rest.remove("new"))
                .filter(|it| !it.is_null())
            {
                fields.insert(String::from("new"), new);
            }
            if let Some(all) = rest.remove("replace_all").or_else(|| rest.remove("all"))
                && all == Value::Bool(true)
            {
                fields.insert(String::from("all"), all);
            }
            if !rest.is_empty() {
                fields.insert(String::from("details"), Value::Object(rest));
            }
        }
        Some(Value::Null) | None => {}
        Some(other) => {
            fields.insert(String::from("details"), other.clone());
        }
    }
    let repeats_path = lifted_path
        .as_deref()
        .is_some_and(|path| ask.paths.len() == 1 && ask.paths[0] == path);
    if !ask.paths.is_empty() && !repeats_path {
        fields.insert(String::from("paths"), json!(ask.paths));
    }
    Value::Object(fields).to_string()
}

#[cfg(test)]
#[path = "permits.test.rs"]
mod tests;
