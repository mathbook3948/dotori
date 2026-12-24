//! The pages dotori waits on for the main session. The model names a page and a condition once;
//! dotori looks at the page every so often with no model running, and wakes the main session on
//! the decision channel once the condition holds or the time is up.

use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;

use dotori_core::BoxFuture;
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
use tokio::sync::Semaphore;
use tokio::sync::mpsc;
use tokio::time;

use crate::confirm::Outcome;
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

pub(crate) struct PageWaits {
    looks: Arc<dyn Looks>,
    delegated: Arc<Delegated>,
    outcomes: mpsc::UnboundedSender<Outcome>,
    room: Arc<Semaphore>,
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
            room: Arc::new(Semaphore::new(MOST)),
        }
    }

    /// Starts the wait `call` asks for and returns at once. What came of it goes to the main
    /// session later, as the outcome `id`.
    pub(crate) fn start(&self, id: u64, call: &ToolCall) -> Result<ToolOutput, ToolError> {
        let asked = Asked::parse(&call.input).map_err(|detail| ToolError { detail })?;
        let host = asked.host().map_err(|detail| ToolError { detail })?;
        let Ok(room) = Arc::clone(&self.room).try_acquire_owned() else {
            return Err(ToolError::from(
                Told::happened(format!("dotori already waits on {MOST} pages"))
                    .next("Wait again once one of them is over."),
            ));
        };
        let job = job_of(&call.id);
        self.delegated.watching(&job, &asked.title, &host);
        let looks = Arc::clone(&self.looks);
        let delegated = Arc::clone(&self.delegated);
        let outcomes = self.outcomes.clone();
        let call = call.id.clone();
        tokio::spawn(async move {
            let _room = room;
            let started = SystemTime::now();
            let end = watch(looks.as_ref(), id, &asked, started).await;
            delegated.watched(&job, matches!(end, End::Met(_)));
            let waited = started.elapsed().unwrap_or_default();
            let _ = outcomes.send(Outcome {
                id,
                call: Some(call),
                tool: String::from(WAIT),
                text: told(&asked, &end, waited),
            });
        });
        Ok(ToolOutput::from(
            Told::happened("dotori now watches the page.").next(
                "Go on with other work, or end your turn. What comes of the wait arrives on \
                 the `decision` channel. Do not wait for the same thing again.",
            ),
        ))
    }
}

async fn watch(looks: &dyn Looks, id: u64, asked: &Asked, started: SystemTime) -> End {
    let tab = Tab::Run(format!("wait-{id}"));
    let input = json!({ "url": asked.url, "until": asked.until, "reload": asked.reload });
    let longest = if asked.reload {
        RELOAD_GAP
    } else {
        LONGEST_GAP
    };
    let mut gap = FIRST_GAP.min(longest);
    let mut told_once = false;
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
