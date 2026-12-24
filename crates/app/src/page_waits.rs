//! The pages dotori waits on for the main session. The model names a page and a condition once;
//! dotori looks at the page every so often with no model running, and wakes the main session on
//! the decision channel once the condition holds or the time is up.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;

use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::record::Record;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_mcp::Tab;
use dotori_mcp::browser::Look;
use dotori_mcp::browser::WAIT;
use reqwest::Url;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio::time;

use crate::confirm::DECISION;
use crate::confirm::Outcome;
use crate::confirm::told_about;
use crate::delegated::Delegated;

const MOST: usize = 4;
const FIRST_GAP: Duration = Duration::from_secs(3);
const LONGEST_GAP: Duration = Duration::from_secs(30);
const RELOAD_GAP: Duration = Duration::from_secs(60);
const DEFAULT_MINUTES: u64 = 60;
const MOST_MINUTES: u64 = 24 * 60;

/// What the main session is told of a wait whose condition held, and of no other.
pub(crate) const HOLDS: &str = "its condition holds on the page";

/// The job a wait shows as, named after the call that started it.
pub(crate) fn job_of(call: &ToolCallId) -> String {
    format!("wait-{}", call.as_str())
}

/// One wait as the model asked for it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Asked {
    pub(crate) title: String,
    url: String,
    until: String,
    #[serde(default = "default_minutes")]
    pub(crate) minutes: u64,
    #[serde(default)]
    reload: bool,
}

fn default_minutes() -> u64 {
    DEFAULT_MINUTES
}

impl Asked {
    pub(crate) fn parse(input: &str) -> Result<Self, String> {
        let asked: Self = serde_json::from_str(input).map_err(|error| error.to_string())?;
        if asked.title.trim().is_empty() || asked.until.trim().is_empty() {
            return Err(String::from("`title` and `until` cannot be empty"));
        }
        if !(1..=MOST_MINUTES).contains(&asked.minutes) {
            return Err(format!("`minutes` is from 1 to {MOST_MINUTES}"));
        }
        asked.host()?;
        Ok(asked)
    }

    fn host(&self) -> Result<String, String> {
        let url = Url::parse(&self.url).map_err(|error| format!("`url` is not a URL: {error}"))?;
        url.host_str()
            .map(str::to_owned)
            .ok_or_else(|| String::from("`url` names no host"))
    }

    fn limit(&self) -> Duration {
        Duration::from_secs(self.minutes * 60)
    }
}

/// Looks once at a watched page, in the browser tab `tab`, wherever the browser is.
pub(crate) trait Looks: Send + Sync {
    fn look(&self, tab: Tab, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum End {
    Met(String),
    Late(Option<String>),
    Refused(String),
}

type Running = HashMap<ToolCallId, (u64, AbortHandle)>;

pub(crate) struct PageWaits {
    looks: Arc<dyn Looks>,
    delegated: Arc<Delegated>,
    outcomes: mpsc::UnboundedSender<Outcome>,
    running: Arc<Mutex<Running>>,
    next_slot: AtomicU64,
}

impl PageWaits {
    pub(crate) fn new(
        looks: Arc<dyn Looks>,
        delegated: Arc<Delegated>,
        outcomes: mpsc::UnboundedSender<Outcome>,
    ) -> Self {
        Self {
            looks,
            delegated,
            outcomes,
            running: Arc::default(),
            next_slot: AtomicU64::new(1),
        }
    }

    /// Starts the wait `call` asks for and returns at once. What came of it goes to the main
    /// session later, as the outcome `id`.
    pub(crate) fn start(&self, id: u64, call: &ToolCall) -> Result<ToolOutput, ToolError> {
        let asked = Asked::parse(&call.input).map_err(|detail| ToolError { detail })?;
        let begun = Begun {
            call: call.id.clone(),
            asked,
            at: SystemTime::now(),
            taken_up: false,
        };
        if !self.begin(id, begun) {
            return Err(ToolError::from(
                Told::happened(format!("dotori already waits on {MOST} pages"))
                    .next("Wait again once one of them is over."),
            ));
        }
        Ok(ToolOutput::from(
            Told::happened("dotori now watches the page.").next(
                "Go on with other work, or end your turn. What comes of the wait arrives on \
                 the `decision` channel. Do not wait for the same thing again.",
            ),
        ))
    }

    /// Takes up every wait `records` tell of that has no end yet, as this PC takes up the main
    /// session: after a restart, or from the PC that ran it before. Each goes on from when it
    /// began, so one whose time is up ends after one more look. `id` names each one's outcome.
    pub(crate) fn take_up(&self, records: &[Record], mut id: impl FnMut() -> u64) {
        for (call, asked, at) in unsettled(records) {
            if self.running.lock().expect("unpoisoned").contains_key(&call) {
                continue;
            }
            let outcome = id();
            let begun = Begun {
                call: call.clone(),
                asked: asked.clone(),
                at,
                taken_up: true,
            };
            if !self.begin(outcome, begun) {
                self.delegated.watched(&job_of(&call), false);
                let _ = self.outcomes.send(Outcome {
                    id: outcome,
                    call: Some(call),
                    tool: String::from(WAIT),
                    text: told(&asked, &End::Late(None), at.elapsed().unwrap_or_default()),
                });
            }
        }
    }

    /// Stops every wait here without ending it, as another PC takes up the main session and
    /// the waits with it.
    pub(crate) fn hand_over(&self) {
        for (_, (_, wait)) in self.running.lock().expect("unpoisoned").drain() {
            wait.abort();
        }
    }

    fn begin(&self, id: u64, begun: Begun) -> bool {
        let Begun {
            call,
            asked,
            at,
            taken_up,
        } = begun;
        let Ok(host) = asked.host() else {
            return false;
        };
        let mut held = self.running.lock().expect("unpoisoned");
        if !held.contains_key(&call) && held.len() >= MOST {
            return false;
        }
        let slot = self.next_slot.fetch_add(1, Ordering::Relaxed);
        let job = job_of(&call);
        let shown = (!taken_up).then_some(asked.title.as_str());
        self.delegated.watching(&job, shown, &host, at);
        let looks = Arc::clone(&self.looks);
        let delegated = Arc::clone(&self.delegated);
        let outcomes = self.outcomes.clone();
        let running = Arc::clone(&self.running);
        let key = call.clone();
        let wait = tokio::spawn(async move {
            let guard = Slot {
                running,
                call: call.clone(),
                slot,
            };
            let end = watch(looks.as_ref(), id, &asked, at, taken_up).await;
            drop(guard);
            delegated.watched(&job, matches!(end, End::Met(_)));
            let _ = outcomes.send(Outcome {
                id,
                call: Some(call),
                tool: String::from(WAIT),
                text: told(&asked, &end, at.elapsed().unwrap_or_default()),
            });
        });
        if let Some((_, older)) = held.insert(key, (slot, wait.abort_handle())) {
            older.abort();
        }
        true
    }
}

struct Slot {
    running: Arc<Mutex<Running>>,
    call: ToolCallId,
    slot: u64,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut held = self.running.lock().expect("unpoisoned");
        if held
            .get(&self.call)
            .is_some_and(|(slot, _)| *slot == self.slot)
        {
            held.remove(&self.call);
        }
    }
}

struct Begun {
    call: ToolCallId,
    asked: Asked,
    at: SystemTime,
    taken_up: bool,
}

fn unsettled(records: &[Record]) -> Vec<(ToolCallId, Asked, SystemTime)> {
    let mut called: HashMap<&ToolCallId, &ToolCall> = HashMap::new();
    let mut open: Vec<(ToolCallId, Asked, SystemTime)> = Vec::new();
    for record in records {
        match &record.entry {
            Entry::Acted { actions, .. } => {
                for action in actions {
                    if let Action::UseTool(call) = action
                        && call.name == WAIT
                    {
                        called.insert(&call.id, call);
                    }
                }
            }
            Entry::ToolReturned {
                call,
                result: Ok(_),
            } => {
                if let Some(asked) = called
                    .get(call)
                    .and_then(|asked| Asked::parse(&asked.input).ok())
                {
                    open.retain(|(older, _, _)| older != call);
                    open.push((call.clone(), asked, record.at));
                }
            }
            Entry::Heard { message, .. }
                if message.address.channel.as_str() == DECISION
                    && message.address.place.as_str() == WAIT =>
            {
                if let Some((_, Some(over))) = told_about(&message.id) {
                    open.retain(|(call, _, _)| *call != over);
                }
            }
            _ => {}
        }
    }
    open
}

async fn watch(
    looks: &dyn Looks,
    id: u64,
    asked: &Asked,
    started: SystemTime,
    taken_up: bool,
) -> End {
    let tab = Tab::Run(format!("wait-{id}"));
    let input = json!({ "url": asked.url, "until": asked.until, "reload": asked.reload });
    let longest = if asked.reload {
        RELOAD_GAP
    } else {
        LONGEST_GAP
    };
    let mut gap = FIRST_GAP.min(longest);
    let mut told_once = taken_up;
    loop {
        let call = ToolCall {
            id: ToolCallId::new(format!("wait-{id}")),
            name: WAIT.into(),
            input: input.to_string(),
        };
        let looked = match looks.look(tab.clone(), call).await {
            Ok(output) => Look::read(&output.text)
                .ok_or_else(|| String::from("the browser answered with no look")),
            Err(error) => Err(error.detail),
        };
        let trouble = match looked {
            Ok(Look::Met { page }) => return End::Met(page),
            Ok(Look::NotYet) => {
                told_once = true;
                None
            }
            Ok(Look::Faulty { why }) | Err(why) if !told_once => return End::Refused(why),
            Ok(Look::Faulty { why }) | Err(why) => Some(why),
        };
        let left = asked
            .limit()
            .saturating_sub(started.elapsed().unwrap_or_default());
        if left.is_zero() {
            return End::Late(trouble);
        }
        time::sleep(gap.min(left)).await;
        gap = (gap * 3 / 2).min(longest);
    }
}

fn told(asked: &Asked, end: &End, waited: Duration) -> String {
    let title = &asked.title;
    let minutes = waited.as_secs().div_ceil(60).max(1);
    match end {
        End::Met(page) => format!(
            "{}\n\nThe page now:\n{page}",
            Told::happened(format!(
                "The wait \"{title}\" is over after {minutes} min: {HOLDS}."
            ))
            .next("Read what the page stopped on before you tell the owner anything.")
            .text()
        ),
        End::Late(trouble) => {
            let last = trouble
                .as_ref()
                .map(|why| format!(" The last look told nothing: {why}"))
                .unwrap_or_default();
            Told::happened(format!(
                "The wait \"{title}\" ended after {minutes} min with its condition never \
                 holding.{last}"
            ))
            .next(format!(
                "read_page with `url` {} shows where the page stands now. Wait again only if \
                 it is still worth it.",
                asked.url
            ))
            .text()
        }
        End::Refused(why) => Told::happened(format!("The wait \"{title}\" did not start: {why}"))
            .next("Fix what it names and wait again.")
            .text(),
    }
}

#[cfg(test)]
#[path = "page_waits.test.rs"]
pub(crate) mod tests;
