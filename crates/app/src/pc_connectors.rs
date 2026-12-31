//! The connectors that work on one of the owner's PCs alone: a program that PC starts, or a server
//! at an address of that PC. Their setup stays with the PC, and the PC tells the others which
//! tools they have, so the main session sees and calls them wherever it runs. A call goes to the
//! PC that has the tool, by that PC's own rule on which calls ask the owner.
//!
//! Two PCs may each have a connector of the same name. Its tools are listed once, and a call says
//! in [`ON`] which PC it is for.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_connectors::peer::hub::Heard;
use dotori_core::lock::locked;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::relay::State;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;

use crate::connector_states;
use crate::main_session::Linked;
use crate::pc_store::PcStore;
use crate::places;
use crate::script_connectors::file::fingerprint;
use crate::settings::Ask;
use crate::settings::RelaySettings;
use crate::settings::Settings;

/// The input that says which PC a call is for, where more than one PC has the tool.
pub(crate) const ON: &str = "dotori_pc";
const KIND: &str = "pc_connectors";
const TELL_BACK: &str = "tell_back";
const MOST_TOLD: usize = 512 * 1024;

/// A connector that works on one PC alone, as that PC tells the others of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Connector {
    pub(crate) name: String,
    pub(crate) ask: Ask,
    /// Tells one setup of the connector from another without saying what it is.
    pub(crate) made: String,
    /// Why it is not connected, while it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) trouble: Option<String>,
    pub(crate) tools: Vec<ConnectorTool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ConnectorTool {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) input_schema: String,
    #[serde(default)]
    pub(crate) only_reads: bool,
}

/// A tool of a connector on the PC with the key `pc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Holder {
    pub(crate) pc: String,
    pub(crate) connector: String,
    pub(crate) ask: Ask,
    pub(crate) made: String,
    pub(crate) tool: ConnectorTool,
}

/// Where a call to a connector's tool goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Goes {
    /// To the tools of this PC, where it may also turn out that there is no such tool.
    Here,
    There(Box<Holder>),
}

/// Who asks for the tools of the other PCs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asker {
    Main,
    /// A sub-session here, which has only the tools whose calls ask nobody.
    SubSession,
}

/// Where this PC's own list comes from.
pub(crate) struct Source {
    pub(crate) settings: PathBuf,
    pub(crate) store: PcStore,
    /// Every connector's tool this PC runs, among others.
    pub(crate) tools: Arc<dyn Toolbox>,
}

impl Source {
    fn read(&self) -> Result<Vec<Connector>, String> {
        let bound: Vec<RelaySettings> = Settings::load(&self.settings)?
            .mcp
            .into_iter()
            .filter(|server| !server.shared())
            .collect();
        if bound.is_empty() {
            return Ok(Vec::new());
        }
        let specs = self.tools.specs();
        let states = connector_states::read(&self.store);
        Ok(bound
            .into_iter()
            .map(|server| self.told(server, &specs, &states))
            .collect())
    }

    fn told(
        &self,
        server: RelaySettings,
        specs: &[ToolSpec],
        states: &BTreeMap<String, State>,
    ) -> Connector {
        let servers: Vec<String> = server.servers().into_iter().map(|(name, _)| name).collect();
        let is_its = |spec: &&ToolSpec| {
            servers
                .iter()
                .any(|name| spec.name.as_str().starts_with(&format!("{name}__")))
        };
        let tools = specs
            .iter()
            .filter(is_its)
            .map(|spec| ConnectorTool {
                name: spec.name.to_string(),
                description: spec.description.clone(),
                input_schema: spec.input_schema.clone(),
                only_reads: self.tools.only_reads(&ToolCall {
                    id: ToolCallId::new("listed"),
                    name: spec.name.to_string(),
                    input: String::from("{}"),
                }),
            })
            .collect();
        let trouble = connector_states::worst(servers.iter().filter_map(|name| states.get(name)))
            .filter(|state| !matches!(state, State::Connected { .. }))
            .map(|state| format!("{state:?}"));
        let ask = server.ask;
        let made = RelaySettings {
            ask: Ask::default(),
            ..server
        };
        Connector {
            name: made.name.clone(),
            ask,
            made: fingerprint(&serde_json::to_string(&made).unwrap_or_default()),
            trouble,
            tools,
        }
    }
}

/// The connectors that work on one PC alone, of this PC and of the others.
#[derive(Default)]
pub(crate) struct PcConnectors {
    own: Mutex<Vec<Connector>>,
    others: Mutex<HashMap<String, Vec<Connector>>>,
}

impl PcConnectors {
    /// Reads this PC's own list again from `source`, and tells the other PCs when it changed.
    /// Settings that do not read leave it as it was.
    pub(crate) fn look(&self, source: &Source, linked: Option<&Linked>) {
        let Ok(now) = source.read() else {
            return;
        };
        let mut own = locked(&self.own);
        if *own == now {
            return;
        }
        *own = now;
        if let Some(linked) = linked {
            linked.hub.broadcast(&message(&own));
        }
    }

    /// Keeps the list another PC told, and tells this PC's to one that just linked. Says whether
    /// `heard` was such a list. Only one of two PCs may notice that they linked again, so the one
    /// that does asks the other to tell its list back.
    pub(crate) fn hear(&self, linked: Option<&Linked>, heard: &Heard) -> bool {
        let tell = |back: bool| {
            if let Some(linked) = linked {
                let mut told = message(&locked(&self.own));
                told[TELL_BACK] = Value::Bool(back);
                linked.hub.send(&heard.public_key, told);
            }
        };
        match heard.message.get("kind").and_then(Value::as_str) {
            Some("linked") => {
                tell(true);
                false
            }
            Some(KIND) => {
                let told = heard
                    .message
                    .get(KIND)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|one| Connector::deserialize(one).ok())
                    .map(Connector::with_its_own_tools)
                    .collect();
                locked(&self.others).insert(heard.public_key.clone(), told);
                if heard.message.get(TELL_BACK) == Some(&Value::Bool(true)) {
                    tell(false);
                }
                true
            }
            _ => false,
        }
    }

    /// The connector of this PC alone that has the tool `name`, with that tool.
    pub(crate) fn own(&self, name: &str) -> Option<(Connector, ConnectorTool)> {
        locked(&self.own).iter().find_map(|connector| {
            let tool = connector.tools.iter().find(|tool| tool.name == name)?;
            Some((connector.clone(), tool.clone()))
        })
    }

    /// The connectors of the owner's other PCs, by the PC's key, sorted by its name. A PC that is
    /// off keeps the ones it last told of, so a call to one says that the PC is off.
    pub(crate) fn elsewhere(&self, linked: &Linked) -> Vec<(String, Vec<Connector>)> {
        let mut others = locked(&self.others);
        if others.values().all(Vec::is_empty) {
            return Vec::new();
        }
        let approved = linked.hub.approved();
        others.retain(|key, _| approved.contains(key));
        let mut listed: Vec<(String, Vec<Connector>)> = others
            .iter()
            .map(|(key, connectors)| (key.clone(), connectors.clone()))
            .collect();
        drop(others);
        listed.sort_by_cached_key(|(key, _)| (linked.hub.name_of(key), key.clone()));
        listed
    }

    fn holders(&self, linked: &Linked, asker: Asker) -> Vec<Holder> {
        self.elsewhere(linked)
            .into_iter()
            .flat_map(|(pc, connectors)| {
                connectors
                    .into_iter()
                    .filter(|connector| asker == Asker::Main || connector.ask.never())
                    .flat_map(move |connector| {
                        let pc = pc.clone();
                        connector.tools.into_iter().map(move |tool| Holder {
                            pc: pc.clone(),
                            connector: connector.name.clone(),
                            ask: connector.ask,
                            made: connector.made.clone(),
                            tool,
                        })
                    })
            })
            .collect()
    }

    /// `specs`, the tools of this PC, with those of the other PCs' connectors.
    pub(crate) fn listed(
        &self,
        linked: &Linked,
        asker: Asker,
        mut specs: Vec<ToolSpec>,
    ) -> Vec<ToolSpec> {
        let mut by_name: BTreeMap<String, Vec<Holder>> = BTreeMap::new();
        for holder in self.holders(linked, asker) {
            by_name
                .entry(holder.tool.name.clone())
                .or_default()
                .push(holder);
        }
        for (name, holders) in by_name {
            let here = specs.iter_mut().find(|spec| spec.name.as_str() == name);
            let mut pcs: Vec<String> = holders
                .iter()
                .map(|holder| linked.hub.name_of(&holder.pc))
                .collect();
            if let Some(spec) = here {
                pcs.insert(0, linked.hub.name_of(&linked.own));
                one_of(spec, &pcs);
                continue;
            }
            let (Some(name), Some(first)) = (ToolName::listed(&name), holders.into_iter().next())
            else {
                continue;
            };
            let mut spec = ToolSpec {
                name,
                description: first.tool.description,
                input_schema: first.tool.input_schema,
            };
            match pcs.as_slice() {
                [pc] => spec
                    .description
                    .push_str(&format!(" It works on the owner's PC {pc}.")),
                _ => one_of(&mut spec, &pcs),
            }
            specs.push(spec);
        }
        specs
    }

    /// Where `call` goes. `has` says whether this PC has the tool itself.
    pub(crate) fn place(
        &self,
        linked: &Linked,
        asker: Asker,
        call: &ToolCall,
        has: impl FnOnce() -> bool,
    ) -> Result<Goes, ToolError> {
        if !call.name.contains("__") {
            return Ok(Goes::Here);
        }
        let mut there: Vec<Holder> = self
            .holders(linked, asker)
            .into_iter()
            .filter(|holder| holder.tool.name == call.name)
            .collect();
        let named = named_in(&call.input);
        if there.is_empty() && named.is_none() {
            return Ok(Goes::Here);
        }
        let here = has();
        if let Some(pc) = named {
            let at = match places::named(Some(linked), &pc) {
                Ok(place) => place.at(),
                Err(error) => match places::known(linked, &pc) {
                    Some(known) => Some(known.public_key),
                    None => return Err(ToolError::new(error)),
                },
            };
            let holder = match at {
                None if here => return Ok(Goes::Here),
                None => None,
                Some(key) => there.into_iter().find(|holder| holder.pc == key),
            };
            return holder
                .map(|holder| Goes::There(Box::new(holder)))
                .ok_or_else(|| ToolError::new(format!("{pc} has no `{}` now", call.name)));
        }
        if !here && there.len() == 1 {
            return Ok(Goes::There(Box::new(there.remove(0))));
        }
        let mut pcs: Vec<String> = there
            .iter()
            .map(|holder| linked.hub.name_of(&holder.pc))
            .collect();
        if here {
            pcs.insert(0, linked.hub.name_of(&linked.own));
        }
        Err(Told::happened(
            "Nothing was done, because more than one of the owner's PCs has this tool and the \
             call does not say which one it is for.",
        )
        .next(format!(
            "Name in `{ON}` the PC that has what the owner is talking about. The PCs are {}.",
            pcs.join(", ")
        ))
        .into())
    }
}

impl Connector {
    fn with_its_own_tools(mut self) -> Self {
        self.tools.retain(|tool| tool.name.contains("__"));
        self
    }
}

impl Holder {
    /// Fails while the PC with this tool cannot be reached.
    pub(crate) fn reached(&self, linked: &Linked) -> Result<(), ToolError> {
        if places::is_reached(linked, &self.pc) {
            return Ok(());
        }
        Err(ToolError::new(format!(
            "the connector `{}` works on {}, which is not linked now, as when it is off or \
             asleep; try again once it is on",
            self.connector,
            linked.hub.name_of(&self.pc)
        )))
    }

    /// What the tool is now, for a card to tell whether it changed since.
    pub(crate) fn bound(&self) -> String {
        bound(&self.pc, &self.made, &self.tool)
    }
}

/// What a tool of the connector set up as `made` on the PC `pc` is now. It reads the same on
/// every PC, so a card goes on when the main session moves.
pub(crate) fn bound(pc: &str, made: &str, tool: &ConnectorTool) -> String {
    fingerprint(&format!("{pc}\n{made}\n{}", tool.input_schema))
}

/// The PC `input` names in [`ON`], if it names one.
pub(crate) fn named_in(input: &str) -> Option<String> {
    serde_json::from_str::<Map<String, Value>>(input)
        .ok()?
        .get(ON)?
        .as_str()
        .filter(|pc| !pc.trim().is_empty())
        .map(str::to_owned)
}

/// `call` as the connector takes it, which knows nothing of [`ON`].
pub(crate) fn without_pc(call: ToolCall) -> ToolCall {
    if !call.name.contains("__") || !call.input.contains(ON) {
        return call;
    }
    let Ok(mut input) = serde_json::from_str::<Map<String, Value>>(&call.input) else {
        return call;
    };
    input.remove(ON);
    ToolCall {
        input: Value::Object(input).to_string(),
        ..call
    }
}

/// Lets `spec` ask for the one of `pcs` a call is for.
fn one_of(spec: &mut ToolSpec, pcs: &[String]) {
    let mut schema = serde_json::from_str::<Map<String, Value>>(&spec.input_schema)
        .unwrap_or_else(|_| Map::from_iter([(String::from("type"), json!("object"))]));
    if let Value::Object(properties) = schema.entry("properties").or_insert_with(|| json!({})) {
        properties.insert(
            String::from(ON),
            json!({
                "type": "string",
                "enum": pcs,
                "description": "The PC this call is for: the one that has what the owner is talking about.",
            }),
        );
    }
    if let Value::Array(required) = schema.entry("required").or_insert_with(|| json!([])) {
        required.push(json!(ON));
    }
    spec.input_schema = Value::Object(schema).to_string();
    spec.description.push_str(&format!(
        " More than one of the owner's PCs has this tool, each its own: {}.",
        pcs.join(", ")
    ));
}

fn message(own: &[Connector]) -> Value {
    let mut told = Vec::new();
    let mut size = 0;
    for connector in own {
        let one = json!(connector);
        size += one.to_string().len();
        if size > MOST_TOLD {
            eprintln!(
                "dotori: the other PCs are not told of the connector {}, as its tools read too long",
                connector.name
            );
            break;
        }
        told.push(one);
    }
    json!({ "kind": KIND, KIND: told })
}

#[cfg(test)]
#[path = "pc_connectors.test.rs"]
mod tests;
