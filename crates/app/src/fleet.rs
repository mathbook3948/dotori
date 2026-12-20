//! The sub-session providers the main session may name: this PC's and the linked PCs'. Each PC
//! tells the others only each provider's id, label and kind, and whether its coding agents run
//! with no sandbox, when they link and when its providers change. Accounts, sign-ins, models and commands stay with the PC. What another PC
//! told is kept only while it stays linked.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_connectors::peer::hub::Heard;
use dotori_core::BoxFuture;
use dotori_core::sub_session::LIST_PROVIDERS;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;

use crate::confirm;
use crate::main_session::Linked;
use crate::settings::ProviderSettings;
use crate::settings::RunnerKind;

const PROVIDERS: &str = "providers";
/// The field of a job's card that names the provider that runs it.
pub(crate) const RUNNER: &str = "runner";
/// The field of a job's card that names the PC that runs it.
pub(crate) const PC: &str = "pc";

/// A provider as the PCs tell each other of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listed {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) kind: RunnerKind,
    #[serde(default)]
    pub(crate) unconfined: bool,
}

impl Listed {
    pub(crate) fn of(provider: &ProviderSettings) -> Self {
        Self {
            id: provider.id.clone(),
            label: provider.label.clone(),
            kind: provider.kind,
            unconfined: false,
        }
    }
}

/// Where a job naming a provider, or naming none, runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Here,
    /// On the linked PC with this key.
    There(String),
    /// Nowhere, for this reason, which the main session reads.
    Nowhere(String),
}

#[derive(Default)]
pub(crate) struct Fleet {
    own: Mutex<Vec<Listed>>,
    others: Mutex<HashMap<String, Vec<Listed>>>,
    linked: OnceLock<Linked>,
    unconfined: AtomicBool,
}

impl Fleet {
    /// Tells the linked PCs of this PC's providers from now on.
    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    /// Takes this PC's providers, and tells the linked PCs when they changed.
    pub(crate) fn set_own(&self, mut listed: Vec<Listed>) {
        let unconfined = self.unconfined.load(Ordering::SeqCst);
        for one in &mut listed {
            one.unconfined = unconfined;
        }
        let mut own = self.own.lock().expect("unpoisoned");
        if *own == listed {
            return;
        }
        *own = listed;
        if let Some(linked) = self.linked.get() {
            linked.hub.broadcast(&message(&own));
        }
    }

    /// Takes whether this PC's coding agents run with no sandbox, and tells the linked PCs when it
    /// changed.
    pub(crate) fn set_unconfined(&self, unconfined: bool) {
        self.unconfined.store(unconfined, Ordering::SeqCst);
        let own = self.own.lock().expect("unpoisoned").clone();
        self.set_own(own);
    }

    /// The job `spec` as the card that asks the owner to allow it shows it: all of its brief, the
    /// folder it names, the provider and the PC that run it, and whether it runs with no sandbox
    /// there.
    pub(crate) fn card(&self, spec: &SubSessionSpec) -> String {
        let pick = |listed: &[Listed]| {
            listed
                .iter()
                .find(|one| Some(one.id.as_str()) == spec.provider.as_deref())
                .or_else(|| spec.provider.is_none().then(|| listed.first()).flatten())
                .cloned()
        };
        let (listed, key) = match self.place(spec.provider.as_deref()) {
            Place::Here => (
                pick(&self.own.lock().expect("unpoisoned")),
                self.linked.get().map(|linked| linked.own.clone()),
            ),
            Place::There(key) => (
                self.others
                    .lock()
                    .expect("unpoisoned")
                    .get(&key)
                    .and_then(|listed| pick(listed)),
                Some(key),
            ),
            Place::Nowhere(_) => (None, None),
        };
        let mut card = serde_json::Map::new();
        card.insert(String::from("title"), Value::from(spec.title.clone()));
        card.insert(String::from("brief"), Value::from(spec.brief.clone()));
        if let Some(folder) = &spec.folder {
            card.insert(String::from("folder"), Value::from(folder.clone()));
        }
        if let Some(listed) = &listed {
            card.insert(String::from(RUNNER), Value::from(listed.label.clone()));
        }
        if let (Some(key), Some(linked)) = (key, self.linked.get()) {
            card.insert(String::from(PC), Value::from(linked.hub.name_of(&key)));
        }
        let card = Value::Object(card).to_string();
        if listed.is_some_and(|listed| listed.unconfined) {
            confirm::unconfined(&card)
        } else {
            card
        }
    }

    /// Sends this PC's providers to a PC that just linked, and keeps the providers another PC
    /// sent. Says whether `heard` was a list of providers.
    pub(crate) fn hear(&self, heard: &Heard) -> bool {
        match heard.message.get("kind").and_then(Value::as_str) {
            Some("linked") => {
                if let Some(linked) = self.linked.get() {
                    let own = self.own.lock().expect("unpoisoned");
                    linked.hub.send(&heard.public_key, message(&own));
                }
                false
            }
            Some(PROVIDERS) => {
                let listed = heard
                    .message
                    .get(PROVIDERS)
                    .and_then(Value::as_array)
                    .map(|listed| {
                        listed
                            .iter()
                            .filter_map(|one| serde_json::from_value(one.clone()).ok())
                            .collect()
                    })
                    .unwrap_or_default();
                self.others
                    .lock()
                    .expect("unpoisoned")
                    .insert(heard.public_key.clone(), listed);
                true
            }
            _ => false,
        }
    }

    fn linked_others(&self) -> Vec<(String, Vec<Listed>)> {
        let Some(linked) = self.linked.get() else {
            return Vec::new();
        };
        let now: Vec<String> = linked
            .hub
            .linked()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let mut others = self.others.lock().expect("unpoisoned");
        others.retain(|key, _| now.contains(key));
        others
            .iter()
            .map(|(key, listed)| (key.clone(), listed.clone()))
            .collect()
    }

    /// Whether the main session has any provider to name.
    pub(crate) fn any(&self) -> bool {
        !self.own.lock().expect("unpoisoned").is_empty()
            || self
                .linked_others()
                .iter()
                .any(|(_, listed)| !listed.is_empty())
    }

    /// Where a job naming `provider` runs. Naming none, it runs on the first provider of the one
    /// PC that has any, wherever the main session runs; while several PCs have providers it runs
    /// nowhere, since the main session moves between PCs and which one runs it is the owner's
    /// matter. An id two PCs both tell of runs nowhere.
    pub(crate) fn place(&self, provider: Option<&str>) -> Place {
        let own = self.own.lock().expect("unpoisoned").clone();
        let Some(id) = provider else {
            let mut having: Vec<Place> = self
                .linked_others()
                .into_iter()
                .filter(|(_, listed)| !listed.is_empty())
                .map(|(key, _)| Place::There(key))
                .collect();
            if !own.is_empty() {
                having.insert(0, Place::Here);
            }
            return match having.len() {
                1 => having.remove(0),
                0 => Place::Nowhere(String::from(
                    "no PC has a sub-session provider; the owner adds one in the settings window",
                )),
                _ => Place::Nowhere(String::from(
                    "more than one PC has sub-session providers, so name one by its id from list_providers",
                )),
            };
        };
        let mut found: Vec<Place> = Vec::new();
        if own.iter().any(|listed| listed.id == id) {
            found.push(Place::Here);
        }
        for (key, listed) in self.linked_others() {
            if listed.iter().any(|listed| listed.id == id) {
                found.push(Place::There(key));
            }
        }
        match found.len() {
            1 => found.remove(0),
            0 => Place::Nowhere(format!(
                "no linked PC has a provider with the id `{id}`; call list_providers for the ones there are now"
            )),
            _ => Place::Nowhere(format!(
                "more than one PC claims the provider id `{id}`, so it runs nowhere"
            )),
        }
    }

    /// The key of the PC a job naming `provider` runs on, to write down with the delegation.
    pub(crate) fn runs_on(&self, provider: Option<&str>) -> Option<String> {
        let linked = self.linked.get()?;
        match self.place(provider) {
            Place::Here => Some(linked.own.clone()),
            Place::There(key) => Some(key),
            Place::Nowhere(_) => None,
        }
    }

    fn listing(&self) -> Value {
        let name = |key: &str| self.linked.get().map(|linked| linked.hub.name_of(key));
        let row = |listed: &Listed, pc: Option<String>| {
            json!({
                "id": listed.id,
                "name": listed.label,
                "kind": listed.kind,
                "pc": pc,
            })
        };
        let own = self.own.lock().expect("unpoisoned").clone();
        let own_name = self.linked.get().and_then(|linked| name(&linked.own));
        let mut rows: Vec<Value> = own
            .iter()
            .map(|listed| row(listed, own_name.clone()))
            .collect();
        for (key, listed) in self.linked_others() {
            rows.extend(listed.iter().map(|listed| row(listed, name(&key))));
        }
        Value::Array(rows)
    }
}

fn message(own: &[Listed]) -> Value {
    json!({ "kind": PROVIDERS, PROVIDERS: own })
}

/// The main session's toolbox with `list_providers` added while any provider is there to name.
pub(crate) struct Listing {
    pub(crate) fleet: Arc<Fleet>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl Toolbox for Listing {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.rest.specs();
        if self.fleet.any() {
            specs.push(ToolSpec {
                name: ToolName::own(LIST_PROVIDERS),
                description: String::from(
                    "Lists the sub-session providers you may hand a job to with `delegate`, on \
                     every PC of the owner, with each one's id, name, kind and PC. A provider \
                     may sign in to an account only its PC has. Without an id, `delegate` uses \
                     the first provider of the one PC that has any, and refuses while several \
                     PCs have some.",
                ),
                input_schema: String::from(r#"{"type":"object","properties":{}}"#),
            });
        }
        specs
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if call.name == LIST_PROVIDERS {
            let listing = self.fleet.listing().to_string();
            return Box::pin(async move { Ok(ToolOutput::from(listing)) });
        }
        self.rest.run(call)
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        self.rest.waits_for_owner(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        self.rest.holds_words(call)
    }
}

#[cfg(test)]
#[path = "fleet.test.rs"]
mod tests;
