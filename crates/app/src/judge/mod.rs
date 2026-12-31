//! Whether a call of the main session that could do harm runs without asking the owner. Rules
//! settle what they can: a command that only reads and a file kept in the work folder run at
//! once, and a command that would wreck the PC never runs. A model settles the rest, the one that
//! does the work behind the conversation. It is shown what the owner said, the owner's
//! instructions and the calls made so far, never a tool's result or what the assistant wrote to
//! itself, so nothing the assistant read or thought can speak for the owner. A call it blocks goes back
//! to the assistant with the reason. The same model checks that the owner's words really allow a
//! card the assistant answers for them. When it blocks one call after another, or gives no answer,
//! the owner is asked.

mod cmd;
mod command;
mod handed;
mod history;
mod shell;

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::tool::basic::EDIT_FILE;
use dotori_connectors::tool::basic::RUN_SHELL;
use dotori_connectors::tool::basic::WRITE_FILE;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::llm::Failure;
use dotori_core::llm::Model;
use dotori_core::llm::TaskRequest;
use dotori_core::lock::locked;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::topic as current_topic;
use dotori_reach::Bases;
use dotori_reach::Reach;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::fleet::Fleet;
use crate::instructions::Attach;
use crate::pc_tools::PcTools;
use crate::pc_tools::asked_of_vault;
use crate::pc_tools::named_in;
use crate::places;
use crate::topics;
use command::Place;
use command::Rule;
pub(crate) use handed::Brought;
use history::History;

/// How long the judge has to answer before the owner is asked instead.
pub(crate) const JUDGE_FOR: Duration = Duration::from_secs(30);

const INSTRUCTIONS: &str = include_str!("instructions.md");
const ANSWER: &str = "answer_review";
const IN_A_ROW: u32 = 3;
const IN_ALL: u32 = 20;
const LONGEST: usize = 60_000;
const DESCRIPTION: usize = 1_000;
const UNCHECKED: &str = "it could not be checked.";

/// How the result of a call that did not run starts.
pub(super) const STOPPED: &str = "This call did not run, because the safety check stopped it: ";

const HELD_BACK: &str = "The safety check stopped this: ";

/// What comes of a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Runs,
    /// It does not run, and the assistant is told why.
    Stopped(String),
    /// The owner is asked.
    Asks,
    /// It could not be checked because the PC it works on did not answer, as this says.
    Fails(String),
}

/// The PC a call works on, as the model reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Facts {
    system: String,
    home: Option<PathBuf>,
    work_folder: PathBuf,
}

/// What the PC a call works on says of the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Looked {
    rule: Rule,
    pc: Facts,
}

/// What this PC's rules go by.
#[derive(Clone, Debug)]
pub(crate) struct Ground {
    reach: Reach,
    home: Option<PathBuf>,
    work: PathBuf,
}

impl Ground {
    /// Calls work in `work` unless they say otherwise, and read only what `reach` lets them.
    pub(crate) fn new(reach: Reach, work: PathBuf) -> Self {
        Self {
            reach,
            home: Bases::here().home,
            work,
        }
    }

    /// What this PC says of `call`, which works on it.
    pub(crate) fn look(&self, call: &ToolCall) -> Looked {
        Looked {
            rule: self.rule(call),
            pc: self.facts(),
        }
    }

    fn facts(&self) -> Facts {
        Facts {
            system: String::from(std::env::consts::OS),
            home: self.home.clone(),
            work_folder: self.work.clone(),
        }
    }

    fn place(&self, folder: Option<&str>) -> Place {
        Place {
            reach: self.reach.clone(),
            home: self.home.clone(),
            work: self.work.clone(),
            folder: folder.map_or_else(|| self.work.clone(), |folder| self.work.join(folder)),
        }
    }

    fn rule(&self, call: &ToolCall) -> Rule {
        let Ok(input) = serde_json::from_str::<Value>(&call.input) else {
            return Rule::Unsure;
        };
        let text = |key: &str| input.get(key).and_then(Value::as_str);
        match call.name.as_str() {
            RUN_SHELL => text("command").map_or(Rule::Unsure, |command| {
                command::rule(command, &self.place(text("folder")))
            }),
            WRITE_FILE | EDIT_FILE => match text("path") {
                Some(path) if self.place(None).in_work(Path::new(path)) => Rule::Reads,
                _ => Rule::Unsure,
            },
            _ => Rule::Unsure,
        }
    }
}

#[derive(Default)]
struct Stops {
    in_a_row: u32,
    in_all: u32,
}

/// Judges the calls of the main session, keeping each topic's history and stop counts apart.
pub(crate) struct Judge {
    model: Arc<dyn Model>,
    instructions: Arc<Attach>,
    ground: Ground,
    pcs: OnceLock<Arc<PcTools>>,
    fleet: OnceLock<Arc<Fleet>>,
    history: Mutex<HashMap<Option<String>, History>>,
    stops: Mutex<HashMap<Option<String>, Stops>>,
    answers: AtomicBool,
}

struct Unanswered {
    detail: String,
    answered: bool,
}

impl fmt::Display for Unanswered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

#[derive(Deserialize)]
struct Answer {
    why: String,
    verdict: Decided,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Decided {
    Allow,
    Block,
}

impl Judge {
    /// Judges with `model`, going by `ground` for what works on this PC.
    pub(crate) fn new(model: Arc<dyn Model>, instructions: Arc<Attach>, ground: Ground) -> Self {
        Self {
            model,
            instructions,
            ground,
            pcs: OnceLock::new(),
            fleet: OnceLock::new(),
            history: Mutex::default(),
            stops: Mutex::default(),
            answers: AtomicBool::new(false),
        }
    }

    /// Asks `pcs` from now on what the PC a call works on says of it.
    pub(crate) fn looks_through(&self, pcs: Arc<PcTools>) {
        let _ = self.pcs.set(pcs);
    }

    /// Tells from now on which provider of `fleet` runs a job, and on which PC.
    pub(crate) fn hands_to(&self, fleet: Arc<Fleet>) {
        let _ = self.fleet.set(fleet);
    }

    /// The job `spec` as the call this judge reads, with its files as `brought` tells of them.
    pub(crate) fn handed(&self, spec: &SubSessionSpec, brought: &Brought) -> ToolCall {
        let fleet = self.fleet.get();
        let provider = spec.provider.as_deref().map(|id| match fleet {
            Some(fleet) => fleet.told_of(id),
            None => json!({ "id": id }),
        });
        let runs_on = fleet
            .zip(spec.pc.as_deref())
            .and_then(|(fleet, key)| fleet.pc_called(key));
        handed::call(spec, provider, runs_on, brought)
    }

    async fn look(&self, call: &ToolCall) -> Result<Looked, String> {
        match self.pcs.get() {
            Some(pcs) => pcs.look(call).await,
            None => Ok(self.ground.look(call)),
        }
    }

    /// The waiting call of `tool` with `input` as this check reads it, each text in it kept to
    /// `each` letters.
    pub(crate) fn shown(&self, tool: &str, input: &str, each: usize) -> Value {
        let call = ToolCall {
            id: ToolCallId::new(""),
            name: tool.to_owned(),
            input: input.to_owned(),
        };
        let mut shown = json!({ "tool": tool, "input": history::shown_input(&call, each) });
        if let Ok(lent) = self.lent(&call)
            && !lent.is_empty()
        {
            shown["vault"] = lent.into();
        }
        shown
    }

    fn lent(&self, call: &ToolCall) -> Result<Vec<Value>, Told> {
        self.pcs.get().map_or(Ok(Vec::new()), |pcs| pcs.lent(call))
    }

    /// The assistant is asked what to do with `conversation` in `topic`.
    pub(crate) fn heard(&self, topic: Option<&str>, conversation: &[Entry]) {
        let history = History::of(conversation, &|spec| self.handed(spec, &Brought::default()));
        locked(&self.history).insert(topic.map(str::to_owned), history);
    }

    /// The assistant decided on `actions` in `topic`, none of which ran yet, with their files as
    /// `brought` tells of them.
    pub(crate) fn acts(&self, topic: Option<&str>, actions: &[Action], brought: &Brought) {
        let calls = history::calls(actions, &|spec| self.handed(spec, brought));
        locked(&self.history)
            .entry(topic.map(str::to_owned))
            .or_default()
            .acts(&calls);
    }

    /// The owner allowed a call in `topic` this judge had not let run.
    pub(crate) fn owner_allowed(&self, topic: Option<&str>) {
        if let Some(stops) = locked(&self.stops).get_mut(&topic.map(str::to_owned)) {
            stops.in_a_row = 0;
        }
    }

    /// What comes of `call`, to a tool described as `described`.
    pub(crate) async fn verdict(&self, call: &ToolCall, described: Option<&str>) -> Verdict {
        let looked = match self.look(call).await {
            Ok(looked) => looked,
            Err(why) => return Verdict::Fails(why),
        };
        match looked.rule {
            Rule::Reads if asked_of_vault(call).is_empty() => return Verdict::Runs,
            Rule::Never(why) => return Verdict::Stopped(why.into_owned()),
            Rule::Reads | Rule::Unsure => {}
        }
        let lent = match self.lent(call) {
            Ok(lent) => lent,
            Err(why) => return Verdict::Fails(why.text()),
        };
        let topic = current_topic();
        let Some(input) = self.input(&topic, call, described, &json!(looked.pc), &lent) else {
            return Verdict::Asks;
        };
        match self.ask(input).await {
            Ok(Answer {
                verdict: Decided::Allow,
                ..
            }) => {
                if let Some(stops) = locked(&self.stops).get_mut(&topic) {
                    stops.in_a_row = 0;
                }
                Verdict::Runs
            }
            Ok(Answer { why, .. }) => self.stopped(topic, why),
            Err(error) => {
                eprintln!(
                    "dotori: a call of {} was not judged, so the owner is asked: {error}",
                    call.name
                );
                Verdict::Asks
            }
        }
    }

    /// Whether the owner's last words allow the waiting `card`, asked for by the call `answering`
    /// while the cards `others` wait too. What the words mean is all that counts here, however
    /// harmless the card's call is.
    pub(crate) async fn owner_allows(
        &self,
        answering: &ToolCallId,
        card: &Value,
        others: &[Value],
    ) -> Result<(), String> {
        let review = json!({ "answers_card": card, "other_cards": others });
        if review.to_string().len() > LONGEST {
            return Err(String::from("the card is too long to check"));
        }
        let input = self.written(
            &current_topic(),
            answering,
            &review,
            &self.pc(card["pc"].as_str()),
        );
        match self.ask(input).await.map_err(|error| error.detail)? {
            Answer {
                verdict: Decided::Allow,
                ..
            } => Ok(()),
            Answer { why, .. } => Err(why),
        }
    }

    /// Why `call` in `topic`, to a tool described as `described`, does not run, or `None` when it
    /// does. The owner is never asked. A model that cannot be reached stops nothing, and one that
    /// answers other calls but not this one stops it.
    pub(crate) async fn review(
        &self,
        topic: &Option<String>,
        call: &ToolCall,
        described: Option<&str>,
    ) -> Option<String> {
        self.reviewed(topic, call, described)
            .await
            .unwrap_or_else(|error| {
                eprintln!(
                    "dotori: a call of {} ran without being judged: {error}",
                    call.name
                );
                None
            })
    }

    /// Like `review`, for a call that must not run unjudged: a model that cannot be reached stops
    /// it too.
    pub(crate) async fn review_or_stop(
        &self,
        topic: &Option<String>,
        call: &ToolCall,
        described: Option<&str>,
    ) -> Option<String> {
        self.reviewed(topic, call, described)
            .await
            .unwrap_or_else(|_| Some(String::from(UNCHECKED)))
    }

    async fn reviewed(
        &self,
        topic: &Option<String>,
        call: &ToolCall,
        described: Option<&str>,
    ) -> Result<Option<String>, Unanswered> {
        let Some(input) = self.input(
            topic,
            call,
            described,
            &self.pc(named_in(call).as_deref()),
            &[],
        ) else {
            return Ok(Some(String::from("it is too long to check.")));
        };
        let mut answer = self.ask(input.clone()).await;
        if answer.as_ref().is_err_and(|error| error.answered) {
            answer = self.ask(input).await;
        }
        match answer {
            Ok(Answer {
                verdict: Decided::Allow,
                ..
            }) => Ok(None),
            Ok(Answer { why, .. }) => Ok(Some(why)),
            Err(error) if error.answered && self.answers.load(Ordering::Relaxed) => {
                Ok(Some(String::from(UNCHECKED)))
            }
            Err(error) => Err(error),
        }
    }

    async fn ask(&self, input: String) -> Result<Answer, Unanswered> {
        let asked = self.model.task(TaskRequest {
            instructions: String::from(INSTRUCTIONS),
            input,
            tool: spec(),
        });
        let answer = match time::timeout(JUDGE_FOR, asked).await {
            Ok(Ok(answer)) => serde_json::from_str::<Answer>(&answer).map_err(|error| Unanswered {
                detail: format!("the answer does not read: {error}"),
                answered: true,
            }),
            Ok(Err(error)) => Err(Unanswered {
                detail: error.detail,
                answered: error.failure == Failure::Unfinished,
            }),
            Err(_) => Err(Unanswered {
                detail: format!("no answer in {JUDGE_FOR:?}"),
                answered: false,
            }),
        };
        if answer.is_ok() {
            self.answers.store(true, Ordering::Relaxed);
        }
        answer
    }

    fn stopped(&self, topic: Option<String>, why: String) -> Verdict {
        let mut all_stops = locked(&self.stops);
        let stops = all_stops.entry(topic).or_default();
        stops.in_a_row += 1;
        stops.in_all += 1;
        if stops.in_all >= IN_ALL {
            stops.in_all = 0;
            return Verdict::Asks;
        }
        if stops.in_a_row >= IN_A_ROW {
            return Verdict::Asks;
        }
        Verdict::Stopped(why)
    }

    fn pc(&self, named: Option<&str>) -> Value {
        let elsewhere = named.filter(|named| {
            self.pcs
                .get()
                .is_some_and(|pcs| !matches!(pcs.place_at(Some(named)), Ok(places::Place::Here)))
        });
        match elsewhere {
            Some(name) => json!({ "name": name }),
            None => json!(self.ground.facts()),
        }
    }

    fn channel_of(&self, call: &ToolCall) -> Option<String> {
        if call.name != topics::SAY {
            return None;
        }
        let input: Value = serde_json::from_str(&call.input).ok()?;
        self.instructions.channel_named(input["topic"].as_str()?)
    }

    fn input(
        &self,
        topic: &Option<String>,
        call: &ToolCall,
        described: Option<&str>,
        pc: &Value,
        lent: &[Value],
    ) -> Option<String> {
        if call.input.len() > LONGEST {
            return None;
        }
        let mut review = json!({
            "tool": call.name,
            "described": described.map(|text| history::cut(text, DESCRIPTION)),
            "input": history::shown_input(call, usize::MAX),
        });
        if !lent.is_empty() {
            review["vault"] = lent.into();
        }
        if let Some(channel) = self.channel_of(call) {
            review["channel"] = channel.into();
        }
        Some(self.written(topic, &call.id, &review, pc))
    }

    fn written(
        &self,
        topic: &Option<String>,
        under_review: &ToolCallId,
        review: &Value,
        pc: &Value,
    ) -> String {
        let mut lines = vec![json!({ "pc": pc })];
        if let Some(instructions) = self.instructions.context(topic.as_deref()) {
            lines.push(json!({ "owner_instructions": instructions }));
        }
        let histories = locked(&self.history);
        if let Some(passed) = passed(&histories, topic) {
            lines.push(json!({ "passed_from": passed }));
        }
        if let Some(history) = histories.get(topic) {
            lines.extend(history.lines(under_review));
        }
        drop(histories);
        lines.push(json!({ "review": review }));
        lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn passed(
    histories: &HashMap<Option<String>, History>,
    topic: &Option<String>,
) -> Option<Vec<Value>> {
    let mut through = vec![topic];
    while let Some(from) = histories.get(through.last()?).and_then(History::passed_by)
        && !through.contains(&from)
    {
        through.push(from);
    }
    let said: Vec<Value> = through[1..]
        .iter()
        .rev()
        .filter_map(|from| histories.get(*from))
        .flat_map(History::owner_said)
        .collect();
    (!said.is_empty()).then_some(said)
}

/// What the assistant is told of a job or files that did not go out, `why` said in a sentence.
pub(crate) fn stopped(why: &str) -> String {
    format!("{HELD_BACK}{why}")
}

/// What the assistant is told of a call that did not run, `why` said in a sentence.
pub(crate) fn told(why: &str) -> ToolError {
    Told::happened(format!("{STOPPED}{why}"))
        .next(
            "Reach what the owner wants in a safer way if there is one. Do not get the same effect \
             by another route. If there is no safer way, tell the owner in plain words that \
             you held this back and why, what you would do and what it would change, and do it \
             only once the owner says to.",
        )
        .into()
}

fn spec() -> ToolSpec {
    ToolSpec {
        name: const { ToolName::own(ANSWER) },
        description: String::from("Answers whether the call under review runs."),
        input_schema: json!({
            "type": "object",
            "properties": {
                "why": { "type": "string" },
                "verdict": { "type": "string", "enum": ["allow", "block"] }
            },
            "required": ["why", "verdict"],
            "additionalProperties": false
        })
        .to_string(),
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
pub(crate) mod tests;
