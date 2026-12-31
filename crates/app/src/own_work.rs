//! Tells the assistant how much of a job it has done itself, so it can finish a small job here
//! and hand a long one to a sub-session. While a job can be handed off, the calls a sub-session
//! could make as well are counted from the last words that asked for something or the last job it
//! handed off, and some results carry the count and how to go on, for the model alone. No call is
//! held up. Going back and forth with a page or the owner is not counted, except in a job another
//! topic passed on: the topic is there to run it, and a sub-session has the same signed-in browser.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;

use dotori_connectors::tool::basic::EDIT_FILE;
use dotori_connectors::tool::basic::READ_FILE;
use dotori_connectors::tool::basic::RUN_SHELL;
use dotori_connectors::tool::basic::WRITE_FILE;
use dotori_connectors::tool::document::READ_DOCUMENT;
use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::lock::locked;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_core::tool::topic as current_topic;
use dotori_mcp::browser::MAIN_TOOLS;
use dotori_mcp::browser::READ;
use dotori_mcp::browser::RUN;
use serde::Deserialize;

use crate::answer_place::follows_up;
use crate::answer_place::working_on;
use crate::outbound::FETCH_URL;
use crate::outbound::only_reads;

const FIRST: usize = 3;
const AGAIN: usize = 5;

fn tells_between(before: usize, made: usize) -> bool {
    let told = |made: usize| (made + AGAIN).saturating_sub(FIRST) / AGAIN;
    told(made) > told(before)
}

fn how_to_go_on(made: usize, passed_on: bool) -> String {
    if passed_on || made >= FIRST + AGAIN {
        let keep = if passed_on {
            "what needs the owner"
        } else {
            "what goes back and forth with a page or the owner"
        };
        return format!(
            "You have made {made} calls for this job that a sub-session could make too, so it is \
             not small. Unless one more call ends it, hand off what is left with delegate in your \
             next reply, with what you found so far in the brief. Keep only {keep}."
        );
    }
    format!(
        "You have made {made} calls for this job that a sub-session could make too. If it is \
         nearly done, finish it yourself. If much is left, hand off the rest with delegate, with \
         what you found so far in the brief, and hand it off now when the owner said such work \
         goes to a sub-session. Keep what goes back and forth with a page or the owner."
    )
}

/// The calls of one job so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Made {
    counted: usize,
    with_owner: bool,
    passed_on: bool,
}

impl Made {
    pub(crate) fn of(conversation: &[Entry]) -> Self {
        let from = conversation
            .iter()
            .rposition(|entry| match entry {
                Entry::Heard { message, .. } => !follows_up(&message.address),
                Entry::Acted { actions, .. } => hands_off(actions),
                _ => false,
            })
            .map_or(0, |at| at + 1);
        let mut made = Self {
            passed_on: working_on(conversation).is_some(),
            ..Self::default()
        };
        for entry in &conversation[from..] {
            if let Entry::Acted { actions, .. } = entry {
                for call in calls(actions) {
                    made.make(call);
                }
            }
        }
        made
    }

    fn make(&mut self, call: &ToolCall) -> bool {
        let name = call.name.as_str();
        self.with_owner |= MAIN_TOOLS.contains(&name);
        let counts = match name {
            FETCH_URL | READ_DOCUMENT | READ_FILE | WRITE_FILE | EDIT_FILE | RUN_SHELL => true,
            READ | RUN => self.passed_on || (!self.with_owner && opens_to_read(call)),
            _ => false,
        };
        self.counted += usize::from(counts);
        counts
    }
}

fn hands_off(actions: &[Action]) -> bool {
    actions
        .iter()
        .any(|action| matches!(action, Action::Delegate(_)))
}

fn calls(actions: &[Action]) -> impl Iterator<Item = &ToolCall> {
    actions.iter().filter_map(|action| match action {
        Action::UseTool(call) => Some(call),
        _ => None,
    })
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Browsing {
    url: Option<String>,
    code: Option<String>,
}

fn opens_to_read(call: &ToolCall) -> bool {
    let input: Browsing = serde_json::from_str(&call.input).unwrap_or_default();
    match call.name.as_str() {
        READ => input.url.is_some(),
        _ => input
            .code
            .and_then(|code| only_reads(&code))
            .is_some_and(|opened| !opened.is_empty()),
    }
}

/// The call of each topic's last reply whose result carries the count, with what it says.
#[derive(Debug, Default)]
pub(crate) struct OwnWork(Mutex<HashMap<Option<String>, (ToolCallId, String)>>);

impl OwnWork {
    /// Takes the `actions` the assistant chose in `topic` after the calls in `made`, before any
    /// of them runs. `can_hand_off` says whether any provider could take a job now.
    pub(crate) fn acts(
        &self,
        topic: Option<&str>,
        mut made: Made,
        actions: &[Action],
        can_hand_off: bool,
    ) {
        let before = made.counted;
        let mut last = None;
        for call in calls(actions) {
            if made.make(call) {
                last = Some(call.id.clone());
            }
        }
        let topic = topic.map(str::to_owned);
        let mut held = self.held();
        match last {
            Some(call)
                if can_hand_off && !hands_off(actions) && tells_between(before, made.counted) =>
            {
                held.insert(topic, (call, how_to_go_on(made.counted, made.passed_on)));
            }
            _ => {
                held.remove(&topic);
            }
        }
    }

    fn told_at(&self, call: &ToolCallId) -> Option<String> {
        let topic = current_topic();
        let mut held = self.held();
        held.get(&topic).filter(|(at, _)| at == call)?;
        held.remove(&topic).map(|(_, go_on)| go_on)
    }

    fn held(&self) -> MutexGuard<'_, HashMap<Option<String>, (ToolCallId, String)>> {
        locked(&self.0)
    }
}

/// The main session's tools, where a result carries how much the assistant did itself once that
/// is worth telling.
pub(crate) struct Counted {
    pub(crate) own_work: Arc<OwnWork>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl Toolbox for Counted {
    fn specs(&self) -> Vec<ToolSpec> {
        self.rest.specs()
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

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let go_on = self.own_work.told_at(&call.id);
            let mut result = self.rest.run(call).await;
            let Some(go_on) = go_on else {
                return result;
            };
            let next = match &mut result {
                Ok(output) => &mut output.next,
                Err(error) => &mut error.next,
            };
            *next = Some(match next.take() {
                Some(own) => format!("{own}\n{go_on}"),
                None => go_on,
            });
            result
        })
    }
}

#[cfg(test)]
#[path = "own_work.test.rs"]
mod tests;
