use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::ThreadRef;
use dotori_core::llm::ModelReply;
use dotori_core::llm::Tokens;
use dotori_core::llm::Unsent;
use dotori_core::message::Attachment;
use dotori_core::message::Content;
use dotori_core::sub_session::LIST_PROVIDERS;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::attachment::Named;

pub(crate) const SAY: &str = "say";
pub(crate) const END_TURN: &str = "end_turn";
const ENDED: &str = "Your turn ended without a message.";
const MAX_FILES: usize = 10;
pub(crate) use dotori_core::sub_session::DELEGATE;

/// One tool call as the provider wrote it. `input` is JSON text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Use {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) input: String,
}

/// A call the connector answered before core saw it: one it turned down, such as `say` without a
/// thread, or `end_turn`. Both are kept as turned down, so a linked PC on an older version still
/// gives the provider a result for `end_turn`. It gives it as a failed one, which changes nothing
/// as the turn is over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rejected {
    pub(crate) id: String,
    pub(crate) detail: String,
    /// The call was `end_turn`, which did what it is for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) ended: bool,
}

/// What a connector stores in `ModelTrace::data`. `ids[k]` is the provider's id for action `k`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Trace {
    pub(crate) raw: Box<RawValue>,
    pub(crate) ids: Vec<String>,
    pub(crate) rejected: Vec<Rejected>,
}

impl Trace {
    /// A coding agent keeps its own words and goes on by itself, so its trace holds none.
    pub(crate) fn of_an_agent(&self) -> bool {
        self.raw.get() == "null"
    }
}

/// The reply split into what core runs and what was turned down, in the provider's order. Words
/// that leave `done` out are not taken for the last ones, unless a call beside them already tells
/// what the model waits for.
#[derive(Debug, Default)]
pub(crate) struct Decided {
    pub(crate) actions: Vec<Action>,
    pub(crate) ids: Vec<String>,
    pub(crate) rejected: Vec<Rejected>,
    pub(crate) more: bool,
}

impl Decided {
    /// `wrote`, the plain text of the reply, when nothing beside it does anything.
    pub(crate) fn unsent(&self, wrote: Option<String>) -> Option<Unsent> {
        let alone = self.actions.is_empty() && self.rejected.iter().all(|call| call.ended);
        wrote.filter(|_| alone).map(|text| Unsent {
            text,
            ended: !self.rejected.is_empty(),
        })
    }
}

#[derive(Deserialize)]
struct SayInput {
    thread: u32,
    #[serde(default)]
    text: String,
    #[serde(default)]
    files: Vec<Named>,
    #[serde(default)]
    privately: bool,
    done: Option<bool>,
}

#[derive(Deserialize)]
struct DelegateInput {
    #[serde(default)]
    title: String,
    brief: String,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    job: Option<String>,
    #[serde(default)]
    files: Vec<Named>,
}

/// Reads the calls of one reply. A reply that hands off a job is not to be called again for
/// more words: the job's result calls the model, and until then it has nothing new to say.
pub(crate) fn decide(uses: Vec<Use>) -> Decided {
    let mut decided = Decided::default();
    let only_says = uses.iter().all(|call| call.name == SAY);
    for call in uses {
        if call.name == END_TURN {
            decided.rejected.push(Rejected {
                id: call.id,
                detail: String::from(ENDED),
                ended: true,
            });
            continue;
        }
        match action_of(&call) {
            Ok(Asked { action, done }) => {
                decided.more = match done {
                    Done::Said(done) => !done,
                    Done::LeftOut => only_says,
                    Done::NotAsked => decided.more,
                };
                decided.ids.push(call.id);
                decided.actions.push(action);
            }
            Err(detail) => decided.rejected.push(Rejected {
                id: call.id,
                detail,
                ended: false,
            }),
        }
    }
    let hands_off = decided
        .actions
        .iter()
        .any(|action| matches!(action, Action::Delegate(_)));
    let ends = decided.rejected.iter().any(|call| call.ended);
    let turned_down = decided.rejected.iter().any(|call| !call.ended);
    decided.more = (decided.more && !hands_off && !ends) || turned_down;
    decided
}

struct Asked {
    action: Action,
    done: Done,
}

enum Done {
    Said(bool),
    LeftOut,
    NotAsked,
}

fn action_of(call: &Use) -> Result<Asked, String> {
    let mut done = Done::NotAsked;
    let action = match call.name.as_str() {
        SAY => {
            let input: SayInput = parse(&call.input)?;
            done = input.done.map_or(Done::LeftOut, Done::Said);
            let content = Content::with_attachments(input.text, unseen(input.files)?)
                .map_err(|_| String::from("`text` and `files` are both empty"))?;
            Action::Say {
                thread: ThreadRef::new(input.thread),
                content,
                privately: input.privately,
            }
        }
        DELEGATE => {
            let input: DelegateInput = parse(&call.input)?;
            if input.brief.trim().is_empty() {
                return Err(String::from("`brief` is empty"));
            }
            let job = input
                .job
                .map(|job| job.trim().to_owned())
                .filter(|job| !job.is_empty());
            if job.is_none() && input.title.trim().is_empty() {
                return Err(String::from("`title` is empty"));
            }
            Action::Delegate(SubSessionSpec {
                title: input.title,
                brief: input.brief,
                folder: input
                    .folder
                    .map(|folder| folder.trim().to_owned())
                    .filter(|folder| !folder.is_empty()),
                provider: input
                    .provider
                    .map(|provider| provider.trim().to_owned())
                    .filter(|provider| !provider.is_empty()),
                job,
                files: unseen(input.files)?,
                ..SubSessionSpec::default()
            })
        }
        _ => Action::UseTool(ToolCall {
            id: ToolCallId::new(call.id.as_str()),
            name: call.name.clone(),
            input: call.input.clone(),
        }),
    };
    Ok(Asked { action, done })
}

fn unseen(files: Vec<Named>) -> Result<Vec<Attachment>, String> {
    if files.len() > MAX_FILES {
        return Err(format!("send at most {MAX_FILES} files at once"));
    }
    Ok(files.into_iter().map(Named::unseen).collect())
}

/// Replaces each file the actions of `reply` name with what `bring` makes of it, given the PC the
/// file is for: the one that runs the job it goes to, or nothing for this one. A call whose file
/// cannot be had is turned down with why, as if the connector had done so, so the model hears it
/// at once.
pub async fn bring_files<'a>(
    reply: &mut ModelReply,
    bring: impl Fn(Attachment, Option<String>) -> BoxFuture<'a, Result<Attachment, String>> + Sync,
) {
    let mut refused = Vec::new();
    for (at, action) in reply.actions.iter_mut().enumerate() {
        let (files, to) = match action {
            Action::Say { content, .. } => (content.attachments_mut(), None),
            Action::Delegate(spec) => (spec.files.as_mut_slice(), spec.pc.clone()),
            Action::UseTool(_) => continue,
        };
        for file in files {
            match bring(file.clone(), to.clone()).await {
                Ok(brought) => *file = brought,
                Err(why) => {
                    refused.push((at, why));
                    break;
                }
            }
        }
    }
    if refused.is_empty() {
        return;
    }
    let mut trace = reply.trace.as_ref().and_then(|trace| {
        serde_json::from_str::<Trace>(&trace.data)
            .ok()
            .filter(|trace| trace.ids.len() == reply.actions.len())
    });
    for (at, detail) in refused.into_iter().rev() {
        reply.actions.remove(at);
        if let Some(trace) = &mut trace {
            let id = trace.ids.remove(at);
            trace.rejected.insert(
                0,
                Rejected {
                    id,
                    detail,
                    ended: false,
                },
            );
        }
    }
    if let (Some(kept), Some(trace)) = (&mut reply.trace, trace)
        && let Ok(data) = serde_json::to_string(&trace)
    {
        kept.data = data;
    }
    reply.more = true;
}

fn parse<'a, T: Deserialize<'a>>(input: &'a str) -> Result<T, String> {
    serde_json::from_str(input).map_err(|error| format!("invalid input: {error}"))
}

/// `raw`, a reply as its provider wrote it, with `done` put on each `say` that leaves it out. A
/// model copies the shape of its own earlier calls, so one shown without `done` teaches it to leave
/// `done` out again. Anthropic's replies are left as they are, as an edited call costs the thinking
/// before it.
pub(crate) fn with_done(raw: Box<RawValue>, done: bool) -> Box<RawValue> {
    let Ok(mut reply) = serde_json::from_str::<Value>(raw.get()) else {
        return raw;
    };
    if !fill_done(&mut reply, done) {
        return raw;
    }
    serde_json::value::to_raw_value(&reply).unwrap_or(raw)
}

fn fill_done(value: &mut Value, done: bool) -> bool {
    match value {
        Value::Array(items) => items
            .iter_mut()
            .fold(false, |filled, item| fill_done(item, done) | filled),
        Value::Object(fields) if fields.get("name").is_some_and(|name| name == SAY) => fields
            .get_mut("arguments")
            .is_some_and(|arguments| fill_arguments(arguments, done)),
        Value::Object(fields) => ["tool_calls", "function"].iter().any(|key| {
            fields
                .get_mut(*key)
                .is_some_and(|inner| fill_done(inner, done))
        }),
        _ => false,
    }
}

fn fill_arguments(arguments: &mut Value, done: bool) -> bool {
    let Value::String(text) = arguments else {
        return false;
    };
    match serde_json::from_str(text) {
        Ok(Value::Object(mut fields)) if !fields.contains_key("done") => {
            fields.insert(String::from("done"), Value::Bool(done));
            *text = Value::Object(fields).to_string();
            true
        }
        _ => false,
    }
}

/// The system prompt with what the app added after it.
pub(crate) fn system(base: &str, context: Option<&str>) -> String {
    match context.filter(|context| !context.trim().is_empty()) {
        Some(context) => format!("{base}\n\n{context}"),
        None => base.to_owned(),
    }
}

/// The zone message times are shown in: the one the request names, or else this PC's.
pub(crate) fn zone(name: Option<&str>) -> TimeZone {
    name.and_then(|name| TimeZone::get(name).ok())
        .unwrap_or_else(TimeZone::system)
}

/// The tools the model sees: the built-in `say` and `end_turn` and, when the toolbox lists
/// providers, `delegate`, then the toolbox's. A toolbox tool that reuses a built-in name is left out.
pub(crate) fn tools(toolbox: &[ToolSpec]) -> Vec<ToolSpec> {
    let mut tools = vec![
        ToolSpec {
            name: ToolName::own(SAY),
            description: String::from(
                "Send a message to a thread. This is the only way anyone sees what you write. \
                 Your turn ends with a message that is `done`. After one that is not, you are \
                 called again right away to send the rest, so never promise more in a message \
                 that is `done`. A reply that also hands off a job ends your turn as well, until \
                 the job's result comes, so put everything you have to say or hand off now in \
                 that one reply. \
                 When others can read the thread, keep the owner's private matters out of it and \
                 send them with `privately`, which goes to a room on the same channel that only \
                 the owner reads.",
            ),
            input_schema: with_file(
                r#"{"type":"object","properties":{"thread":{"type":"integer","description":"The thread number from the message you answer."},"text":{"type":"string","description":"What to send."},"files":{"type":"array","items":FILE,"description":"Files to send after the text."},"privately":{"type":"boolean","description":"Send it to the owner alone on the thread's channel instead of to the thread."},"done":{"type":"boolean","description":"True when you have said all you can say now, also when you wait for the owner or a sub-session. False when any part of your answer is still to come, or you say here that you start something now and its call is not in this reply. Work that already runs, is scheduled, or waits for the owner is not still to come."}},"required":["thread","text","done"],"additionalProperties":false}"#,
            ),
        },
        ToolSpec {
            name: ToolName::own(END_TURN),
            description: String::from(
                "End your turn without a message, when nobody needs to hear more from you now. \
                 Write nothing beside it. Never call it while a question, a result or a failure \
                 the owner has not heard of is open: send that with `say`.",
            ),
            input_schema: String::from(
                r#"{"type":"object","properties":{},"additionalProperties":false}"#,
            ),
        },
        ToolSpec {
            name: ToolName::own(DELEGATE),
            description: String::from(
                "Hand a job to a sub-session that works on its own, with your browsers and its \
                 own shell and files. A site opens on the PC logged in to it, whichever PC the job \
                 runs on. The brief is all it knows, nobody answers its questions, and only its final result comes back, with the files it made for you or the owner.\n\
                 A job that belongs to another of the owner's channels is not yours to hand off: \
                 pass it there with say_to_topic.\n\
                 Do the job yourself only when one of these holds:\n\
                 - It goes back and forth with a page or the owner, such as a sign-in and the \
                 clicks and typing that follow it, and no other channel passed it on to this one. \
                 The sub-session cannot ask the owner \
                 to fill anything, but it uses the browser still signed in, and vault accounts set \
                 not to ask, so hand off what is only long reading there.\n\
                 - It needs the owner partway, such as a choice. Ask before or after, and hand off \
                 the work in between.\n\
                 - It needs connectors, the owner's screen, channels, rooms, saving or changing \
                 memory, instructions or routines, which a sub-session may not have. Do that part \
                 yourself and hand off the rest, with what it returned in the brief.\n\
                 - It is small: a few pages, documents, files or shell commands.\n\
                 Hand off everything else. While you do a job yourself, a <next> tag tells you now \
                 and then how many calls you have made for it. Then finish it if it is nearly done, \
                 and hand off the rest if much is left, with what you found so far in the brief.\n\
                 To change or add to a job that still runs, call say_to_job. To continue one \
                 that finished, was stopped or hit its usage limit in the same sub-session \
                 context, pass its `job` id from `<sub_session>` with only the follow-up `brief`.\n\
                 To choose its PC and provider, call list_providers first and name one by its \
                 id. The folder is on that provider's PC.",
            ),
            input_schema: with_file(
                r#"{"type":"object","properties":{"title":{"type":"string","description":"A few words naming the job, in the language the owner writes in. Required for a new job; leave it out when continuing a `job`."},"brief":{"type":"string","description":"Everything the sub-session needs to know to do the job, or the follow-up request when continuing a `job`. The owner can read it beside the job."},"folder":{"type":"string","description":"An absolute folder on the owner's PC the job is about, such as a project to change. The sub-session works there: its relative paths and commands start in it."},"provider":{"type":"string","description":"The id of the provider to run it, from list_providers. Leave it out only while one PC alone has providers."},"files":{"type":"array","items":FILE,"description":"Files the job needs. They are copied to the PC it runs on."},"job":{"type":"string","description":"The `job` id from an earlier `<sub_session>` to resume in the same coding-agent session. Leave out title, folder, and provider when continuing."}},"required":["brief"],"additionalProperties":false}"#,
            ),
        },
    ];
    if !toolbox.iter().any(|spec| spec.name == LIST_PROVIDERS) {
        tools.retain(|spec| spec.name != DELEGATE);
    }
    tools.extend(
        toolbox
            .iter()
            .filter(|spec| spec.name != SAY && spec.name != END_TURN && spec.name != DELEGATE)
            .cloned(),
    );
    tools
}

fn with_file(schema: &str) -> String {
    schema.replace("FILE", &Named::schema().to_string())
}

/// Says how much of a summary's input the provider read from its cache.
pub(super) fn cache_line(provider: &str, tokens: &Tokens) -> String {
    format!(
        "{provider} summary read {} of {} input tokens from the cache",
        tokens.cache_read,
        tokens.input + tokens.cache_read + tokens.cache_write
    )
}

#[cfg(test)]
#[path = "reply.test.rs"]
mod tests;
