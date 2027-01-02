//! The sub-session providers the main session may name: this PC's and the linked PCs'. Each PC
//! tells the others only each provider's id, label and kind, and whether it can carry the main
//! conversation, when they link and when either changes. Accounts, sign-ins, models and commands
//! stay with the PC, except that a job's card names the model that ran it. What another PC told is
//! listed only while it is linked.
//!
//! Only one of two PCs may notice that they lost each other and linked again, as when the other
//! still holds a line that is gone. So the one that notices asks the other to tell it back.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use dotori_connectors::peer::hub::Heard;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::BoxFuture;
use dotori_core::clock::now_ms;
use dotori_core::conversation::Entry;
use dotori_core::record::Record;
use dotori_core::sub_session::LIST_PROVIDERS;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;

use crate::instructions::one_line;
use crate::job_list::lasted;
use crate::main_session::Linked;
use crate::settings::ProviderSettings;
use crate::settings::RunnerKind;

const PROVIDERS: &str = "providers";
const CARRIES: &str = "carries";
const ANSWERS_AGAIN: &str = "answers_again";
const TELL_BACK: &str = "tell_back";
const WHY_LONGEST_CHARS: usize = 200;
const MOST_FACTS: usize = 10;

/// A provider as the PCs tell each other of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listed {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) kind: RunnerKind,
}

impl Listed {
    pub(crate) fn of(provider: &ProviderSettings) -> Self {
        Self {
            id: provider.id.clone(),
            label: provider.label.clone(),
            kind: provider.kind,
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct Told {
    listed: Vec<Listed>,
    carries: bool,
    answers_again: bool,
}

impl Default for Told {
    fn default() -> Self {
        Self {
            listed: Vec::new(),
            carries: true,
            answers_again: true,
        }
    }
}

#[derive(Default)]
pub(crate) struct Fleet {
    own: Mutex<Told>,
    others: Mutex<HashMap<String, Told>>,
    linked: OnceLock<Linked>,
}

impl Fleet {
    /// Tells the linked PCs of this PC's providers from now on.
    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    /// Takes this PC's providers, and tells the linked PCs when they changed.
    pub(crate) fn set_own(&self, listed: Vec<Listed>) {
        self.tell(|own| own.listed = listed);
    }

    /// Takes whether this PC can carry the main conversation, and tells the linked PCs when it
    /// changed.
    pub(crate) fn set_carries(&self, carries: bool) {
        self.tell(|own| own.carries = carries);
    }

    fn tell(&self, change: impl FnOnce(&mut Told)) {
        let mut own = self.own.lock().expect("unpoisoned");
        let before = own.clone();
        change(&mut own);
        if *own == before {
            return;
        }
        if let Some(linked) = self.linked.get() {
            linked.hub.broadcast(&message(&own));
        }
    }

    /// Whether a linked PC can carry the main conversation, as it last told.
    pub(crate) fn another_carries(&self) -> bool {
        self.linked_others().iter().any(|(_, told)| told.carries)
    }

    /// Sends this PC's providers to a PC that just linked, and keeps the providers another PC
    /// sent. Says whether `heard` was a list of providers.
    pub(crate) fn hear(&self, heard: &Heard) -> bool {
        match heard.message.get("kind").and_then(Value::as_str) {
            Some("linked") => {
                if let Some(linked) = self.linked.get() {
                    let mut asking = message(&self.own.lock().expect("unpoisoned"));
                    asking[TELL_BACK] = Value::Bool(true);
                    linked.hub.send(&heard.public_key, asking);
                }
                false
            }
            Some(PROVIDERS) => {
                let carries = heard
                    .message
                    .get(CARRIES)
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let answers_again = heard
                    .message
                    .get(ANSWERS_AGAIN)
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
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
                self.others.lock().expect("unpoisoned").insert(
                    heard.public_key.clone(),
                    Told {
                        listed,
                        carries,
                        answers_again,
                    },
                );
                let asked = heard.message.get(TELL_BACK).and_then(Value::as_bool);
                if let Some(linked) = self.linked.get().filter(|_| asked == Some(true)) {
                    let own = message(&self.own.lock().expect("unpoisoned"));
                    linked.hub.send(&heard.public_key, own);
                }
                true
            }
            _ => false,
        }
    }

    /// Whether the PC with `key` answers a word about a job again when it hears it again, so the
    /// word may be repeated until its answer comes. A dotori up to 0.1.14 does not say so.
    pub(crate) fn answers_again(&self, key: &str) -> bool {
        self.others
            .lock()
            .expect("unpoisoned")
            .get(key)
            .is_some_and(|told| told.answers_again)
    }

    fn linked_others(&self) -> Vec<(String, Told)> {
        let Some(linked) = self.linked.get() else {
            return Vec::new();
        };
        let now: Vec<String> = linked
            .hub
            .linked()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let others = self.others.lock().expect("unpoisoned");
        others
            .iter()
            .filter(|(key, _)| now.contains(key))
            .map(|(key, told)| (key.clone(), told.clone()))
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn forget_others(&self) {
        self.others.lock().expect("unpoisoned").clear();
    }

    fn others_known(&self) -> Vec<(String, Told)> {
        let Some(linked) = self.linked.get() else {
            return Vec::new();
        };
        let approved = linked.hub.approved();
        let mut others = self.others.lock().expect("unpoisoned");
        others.retain(|key, _| approved.contains(key));
        others
            .iter()
            .map(|(key, told)| (key.clone(), told.clone()))
            .collect()
    }

    /// Whether the main session has any provider to name.
    pub(crate) fn any(&self) -> bool {
        !self.own.lock().expect("unpoisoned").listed.is_empty()
            || self
                .linked_others()
                .iter()
                .any(|(_, told)| !told.listed.is_empty())
    }

    /// Where a job naming `provider` runs. Naming none, it runs on the first provider of the one
    /// PC that has any, wherever the main session runs; while several PCs have providers it runs
    /// nowhere, since the main session moves between PCs and which one runs it is the owner's
    /// matter. An id two PCs both tell of runs nowhere.
    /// A PC that is not linked now is named only when no linked one fits, as it may link again
    /// while it is offered the job.
    pub(crate) fn place(&self, provider: Option<&str>) -> Place {
        let own = self.own.lock().expect("unpoisoned").clone();
        let has = |told: &Told| match provider {
            Some(id) => told.listed.iter().any(|listed| listed.id == id),
            None => !told.listed.is_empty(),
        };
        let there = |others: Vec<(String, Told)>| {
            let having = others.into_iter().filter(|(_, told)| has(told));
            having.map(|(key, _)| Place::There(key)).collect()
        };
        let mut found: Vec<Place> = there(self.linked_others());
        if has(&own) {
            found.insert(0, Place::Here);
        }
        if found.is_empty() {
            found = there(self.others_known());
        }
        match (found.len(), provider) {
            (1, _) => found.remove(0),
            (0, None) => Place::Nowhere(String::from(
                "no PC has a sub-session provider; the owner adds one in the settings window",
            )),
            (0, Some(id)) => Place::Nowhere(format!(
                "no linked PC has a provider with the id `{id}`; call list_providers for the ones there are now"
            )),
            (_, None) => Place::Nowhere(String::from(
                "more than one PC has sub-session providers, so name one by its id from list_providers",
            )),
            (_, Some(id)) => Place::Nowhere(format!(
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

    /// The id of the provider a job naming none runs on, when one PC alone has providers.
    pub(crate) fn default_provider(&self) -> Option<String> {
        let own = self.own.lock().expect("unpoisoned").listed.clone();
        let mut having: Vec<String> = self
            .linked_others()
            .into_iter()
            .filter_map(|(_, told)| told.listed.first().map(|listed| listed.id.clone()))
            .collect();
        if let Some(first) = own.first() {
            having.insert(0, first.id.clone());
        }
        (having.len() == 1).then(|| having.remove(0))
    }

    /// The provider `id` by its name and kind, so far as any PC told of it.
    pub(crate) fn told_of(&self, id: &str) -> Value {
        let own = self.own.lock().expect("unpoisoned").listed.clone();
        let others = self.others_known();
        let mut listed = own
            .iter()
            .chain(others.iter().flat_map(|(_, told)| &told.listed));
        match listed.find(|listed| listed.id == id) {
            Some(listed) => json!({ "id": id, "name": listed.label, "kind": listed.kind }),
            None => json!({ "id": id }),
        }
    }

    /// What the owner calls the PC with `key`.
    pub(crate) fn pc_called(&self, key: &str) -> Option<String> {
        Some(self.linked.get()?.hub.name_of(key))
    }

    /// Whether `place` resolves to the PC with key `pc`.
    pub(crate) fn place_matches(&self, place: &Place, pc: &str) -> bool {
        match place {
            Place::Here => self.linked.get().is_some_and(|linked| linked.own == pc),
            Place::There(key) => key == pc,
            Place::Nowhere(_) => false,
        }
    }

    fn listing(&self) -> Vec<Value> {
        let name = |key: &str| self.linked.get().map(|linked| linked.hub.name_of(key));
        let row = |listed: &Listed, pc: Option<String>| {
            json!({
                "id": listed.id,
                "name": listed.label,
                "kind": listed.kind,
                "pc": pc,
            })
        };
        let own = self.own.lock().expect("unpoisoned").listed.clone();
        let own_name = self.linked.get().and_then(|linked| name(&linked.own));
        let mut rows: Vec<Value> = own
            .iter()
            .map(|listed| row(listed, own_name.clone()))
            .collect();
        for (key, told) in self.linked_others() {
            rows.extend(told.listed.iter().map(|listed| row(listed, name(&key))));
        }
        rows
    }
}

fn last_job(last: &Record, now: i64) -> Value {
    let at = last.at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let ago = now - i64::try_from(at.as_millis()).unwrap_or(now);
    let mut told = json!({ "ago": lasted(ago) });
    if let Entry::SubSessionReturned { outcome, .. } = &last.entry {
        let finished = matches!(outcome, SubSessionOutcome::Finished(_));
        told["finished"] = json!(finished);
        if !finished {
            told["why"] = json!(
                outcome
                    .text()
                    .chars()
                    .take(WHY_LONGEST_CHARS)
                    .collect::<String>()
            );
        }
    }
    told
}

fn message(own: &Told) -> Value {
    json!({
        "kind": PROVIDERS,
        PROVIDERS: own.listed,
        CARRIES: own.carries,
        ANSWERS_AGAIN: own.answers_again,
    })
}

/// The main session's toolbox with `list_providers` added while any provider is there to name.
/// Which PC a job goes to is picked from that list, and a message about the job seldom reads like
/// what the owner said of the PCs, so the list comes with the facts memory has about them.
pub(crate) struct Listing {
    pub(crate) fleet: Arc<Fleet>,
    /// Where how the last job of each provider went is read.
    pub(crate) record: SqliteStore,
    pub(crate) memory: Arc<Memory>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl Listing {
    async fn listed(&self) -> String {
        let mut rows = self.fleet.listing();
        for row in &mut rows {
            let id = row["id"].as_str().unwrap_or_default();
            if let Ok(Some(last)) = self.record.last_returned(id).await {
                row["last_job"] = last_job(&last, now_ms());
            }
        }
        let listing = Value::Array(rows);
        let pcs = pcs_in(&listing);
        let facts = if pcs.is_empty() {
            Vec::new()
        } else {
            self.memory
                .facts_about(pcs, MOST_FACTS)
                .await
                .unwrap_or_else(|error| {
                    eprintln!(
                        "dotori: the list of providers goes without what memory says: {error}"
                    );
                    Vec::new()
                })
        };
        with_facts(&listing, &facts)
    }
}

fn pcs_in(listing: &Value) -> Vec<String> {
    let mut pcs: Vec<String> = Vec::new();
    for row in listing.as_array().into_iter().flatten() {
        if let Some(pc) = row["pc"].as_str()
            && !pcs.iter().any(|held| held == pc)
        {
            pcs.push(pc.to_owned());
        }
    }
    pcs
}

fn with_facts(listing: &Value, facts: &[FoundFact]) -> String {
    let mut text = listing.to_string();
    if !facts.is_empty() {
        text.push_str("\n\nWhat memory says about these PCs:");
        for fact in facts {
            text.push_str("\n- ");
            text.push_str(&one_line(&fact.text));
        }
    }
    text
}

impl Toolbox for Listing {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.rest.specs();
        if self.fleet.any() {
            specs.push(ToolSpec {
                name: ToolName::own(LIST_PROVIDERS),
                description: String::from(
                    "Lists the sub-session providers you may hand a job to with `delegate`, on \
                     every PC of the owner, with each one's id, name, kind and PC, and then what memory \
                     says about those PCs. When that tells which PC a job belongs on and the \
                     owner named no other, hand it to one there, and if none there can take it, \
                     tell the owner instead of using another PC. A provider \
                     may sign in to an account only its PC has. `last_job` is how the newest job \
                     it was handed went. Trust it over an older failure you remember: a provider \
                     whose last job finished works. Without an id, `delegate` uses \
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
            return Box::pin(async move { Ok(ToolOutput::from(self.listed().await)) });
        }
        self.rest.run(call)
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        self.rest.waits_for_owner(call)
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        self.rest.only_reads(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        self.rest.holds_words(call)
    }
}

#[cfg(test)]
#[path = "fleet.test.rs"]
mod tests;
