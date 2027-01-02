//! What the main session does that could carry the owner's words or files out, or start work, on
//! the word of something it only read. While nothing from outside is in the conversation all of
//! it runs. Afterwards rules settle what they can: an address a page or a person gave whole, that
//! site's front page, a search and a page script that only reads run at once. A server on the PC
//! itself opens at once only when the owner wrote its address. The judge settles
//! the rest. It is also what keeps two topics from talking to each other without end, so after
//! many words passed on for the same words of the owner, none goes out unjudged, and after far
//! more none goes out at all. The owner is never
//! asked here: a stopped act goes back to the assistant with the reason.

mod script;
mod seen;

pub(crate) use script::only_reads;

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::lock::locked;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::sub_session::SAY_TO_JOB;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_core::tool::topic as current_topic;
use dotori_mcp::browser::READ;
use dotori_mcp::browser::RUN;
use dotori_mcp::browser::SCREENSHOT;
use serde_json::Value;
use serde_json::json;

use crate::judge;
use crate::judge::Brought;
use crate::judge::Judge;
use crate::main_tools;
use crate::topics;
use seen::Seen;
use seen::holds_a_server;

pub(crate) const FETCH_URL: &str = "fetch_url";
const SEND_FILES: &str = "send_files";
const UNJUDGED_PASSES: usize = 20;
const MOST_PASSES: usize = 100;

type Asked = (ChannelId, ExternalMessageId);

#[derive(Default)]
struct Carried {
    outside: bool,
    outside_since_owner: bool,
    summarized: bool,
    passed_on: usize,
    asked: HashSet<Asked>,
    seen: Seen,
    shared: HashMap<ThreadRef, Room>,
    owner_wrote_in: Option<ThreadRef>,
}

#[derive(Clone)]
struct Room {
    channel: ChannelId,
    place: Place,
    readers: String,
}

struct StoppedFiles {
    channel: ChannelId,
    place: Place,
    files: Vec<String>,
    why: String,
}

/// Decides on what leaves the main session, keeping what each topic carries apart.
pub(crate) struct Outbound {
    judge: Arc<Judge>,
    carried: Mutex<HashMap<Option<String>, Carried>>,
    jobs: Mutex<HashMap<String, String>>,
    files: Mutex<Vec<StoppedFiles>>,
}

impl Outbound {
    pub(crate) fn new(judge: Arc<Judge>) -> Self {
        Self {
            judge,
            carried: Mutex::default(),
            jobs: Mutex::default(),
            files: Mutex::default(),
        }
    }

    /// The assistant is asked what to do with `conversation` in `topic`. How often it passed words
    /// on, the addresses it saw and whether it held outside text outlive a summary that took them
    /// out of the conversation.
    pub(crate) fn heard(&self, topic: Option<&str>, conversation: &[Entry]) {
        let mut carried = locked(&self.carried);
        let before = carried.remove(&topic.map(str::to_owned));
        carried.insert(
            topic.map(str::to_owned),
            Carried::of(conversation).going_on_from(before),
        );
    }

    /// Decides on the jobs and files among `actions`, which the assistant chose in `topic` and
    /// none of which ran yet, with their files as `brought` tells of them.
    pub(crate) async fn acts(&self, topic: Option<&str>, actions: &[Action], brought: &Brought) {
        let topic = topic.map(str::to_owned);
        for action in actions {
            match action {
                Action::Delegate(spec)
                    if self.carries(&topic, |held| held.outside_since_owner) == Some(true) =>
                {
                    if let Some(why) = self
                        .judge
                        .review(&topic, &self.judge.handed(spec, brought), None)
                        .await
                    {
                        locked(&self.jobs).insert(spec.id.clone(), why);
                    }
                }
                Action::Say {
                    thread,
                    content,
                    privately: false,
                } if !content.attachments().is_empty() => {
                    let sent = locked(&self.carried)
                        .get(&topic)
                        .filter(|held| held.holds_outside())
                        .and_then(|held| {
                            let room = held.shared.get(thread)?.clone();
                            Some((room, held.owner_wrote_in == Some(*thread)))
                        });
                    let Some((room, asked_here)) = sent else {
                        continue;
                    };
                    let call = sending(&room, asked_here, content, brought);
                    if let Some(why) = self.judge.review(&topic, &call, None).await {
                        locked(&self.files).push(StoppedFiles {
                            channel: room.channel,
                            place: room.place,
                            files: paths(content),
                            why,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// Why `call`, to a tool described as `described`, does not run, or `None` when it does.
    pub(crate) async fn stops(&self, call: &ToolCall, described: Option<&str>) -> Option<String> {
        let topic = current_topic();
        let passes = match call.name == topics::SAY {
            true => self.passes_on(&topic),
            false => 0,
        };
        if passes > MOST_PASSES {
            return Some(String::from(
                "words went back and forth between the channels very many times since the owner \
                 last asked for something.",
            ));
        }
        if self.carries(&topic, |held| held.lets(call)).unwrap_or(true) {
            return None;
        }
        if passes > UNJUDGED_PASSES || opens_a_server(call) {
            self.judge.review_or_stop(&topic, call, described).await
        } else {
            self.judge.review(&topic, call, described).await
        }
    }

    fn passes_on(&self, topic: &Option<String>) -> usize {
        locked(&self.carried).get_mut(topic).map_or(0, |held| {
            held.passed_on += 1;
            held.passed_on
        })
    }

    /// Why the job `id` does not start, or `None` when it does.
    pub(crate) fn stops_job(&self, id: &str) -> Option<String> {
        locked(&self.jobs).remove(id)
    }

    /// Why `content` is not sent to `place` on `channel`, or `None` when it is.
    pub(crate) fn stops_files(
        &self,
        channel: &ChannelId,
        place: &Place,
        content: &Content,
    ) -> Option<String> {
        if content.attachments().is_empty() {
            return None;
        }
        let files = paths(content);
        let mut stopped = locked(&self.files);
        let at = stopped.iter().position(|stopped| {
            &stopped.channel == channel && &stopped.place == place && stopped.files == files
        })?;
        Some(stopped.remove(at).why)
    }

    fn carries<T>(&self, topic: &Option<String>, ask: impl Fn(&Carried) -> T) -> Option<T> {
        locked(&self.carried).get(topic).map(ask)
    }
}

impl Carried {
    fn of(conversation: &[Entry]) -> Self {
        let mut carried = Self::default();
        let mut pages: HashSet<&ToolCallId> = HashSet::new();
        let mut own: HashSet<&ToolCallId> = HashSet::new();
        for entry in conversation {
            match entry {
                Entry::Acted { actions, .. } => {
                    for action in actions {
                        match action {
                            Action::UseTool(call) => {
                                carried.seen.wrote(&call.input);
                                carried.passed_on += usize::from(call.name == topics::SAY);
                                if [FETCH_URL, READ].contains(&call.name.as_str()) {
                                    pages.insert(&call.id);
                                }
                                if main_tools::tells_only_its_own(&call.name) {
                                    own.insert(&call.id);
                                }
                            }
                            Action::Say { content, .. } => carried.seen.wrote(content.as_str()),
                            Action::Delegate(spec) => carried.seen.wrote(&spec.brief),
                        }
                    }
                }
                Entry::Heard { thread, message } => {
                    if main_tools::is_decision(message) {
                        continue;
                    }
                    if let Some(asked) = asked_by(message)
                        && carried.asked.insert(asked)
                    {
                        carried.passed_on = 0;
                    }
                    let owner = message.sender.role == Role::Owner;
                    carried.outside |= !owner;
                    if owner {
                        carried.owner_wrote_in = Some(*thread);
                    }
                    carried.outside_since_owner = !owner;
                    match message.sender.role {
                        Role::Owner => carried.seen.owner_wrote(message.content.as_str()),
                        Role::Other => carried.seen.saw(message.content.as_str()),
                        Role::Dotori => {
                            for said in message.content.owner_said() {
                                carried.seen.owner_wrote(&said.text);
                            }
                        }
                        Role::Routine | Role::CheckIn => {}
                    }
                    if message.audience == Some(Audience::Owner) {
                        carried.shared.remove(thread);
                    } else {
                        carried.shared.insert(
                            *thread,
                            Room {
                                channel: message.address.channel.clone(),
                                place: message.address.place.clone(),
                                readers: message
                                    .audience
                                    .as_ref()
                                    .map_or_else(|| String::from("not known"), Audience::readers),
                            },
                        );
                    }
                }
                Entry::ToolReturned { call, result } => {
                    if !own.contains(call) {
                        carried.outside = true;
                        carried.outside_since_owner = true;
                    }
                    if let Ok(output) = result
                        && pages.contains(call)
                    {
                        carried.seen.saw(&output.text);
                    }
                }
                Entry::SubSessionReturned { .. } => {
                    carried.outside = true;
                    carried.outside_since_owner = true;
                }
                Entry::Summarized { .. } => {
                    carried.summarized = true;
                    carried.outside_since_owner = true;
                }
                _ => {}
            }
        }
        carried
    }

    fn going_on_from(mut self, before: Option<Self>) -> Self {
        if let Some(before) = before {
            if self.asked.is_subset(&before.asked) {
                self.passed_on = self.passed_on.max(before.passed_on);
            }
            self.outside |= self.summarized && before.outside;
            self.asked.extend(before.asked);
            self.seen.also(before.seen);
        }
        self
    }

    fn holds_outside(&self) -> bool {
        self.outside || self.outside_since_owner
    }

    fn lets(&self, call: &ToolCall) -> bool {
        let input = serde_json::from_str::<Value>(&call.input).unwrap_or_default();
        let text = |key: &str| input.get(key).and_then(Value::as_str);
        match call.name.as_str() {
            topics::SAY | SAY_TO_JOB => !self.outside_since_owner,
            FETCH_URL | READ => {
                !self.holds_outside() || text("url").is_none_or(|address| self.seen.frees(address))
            }
            SCREENSHOT => {
                !self.holds_outside() || text("url").is_some_and(|address| self.seen.frees(address))
            }
            RUN => {
                !self.holds_outside()
                    || text("code")
                        .and_then(script::only_reads)
                        .is_some_and(|opened| opened.iter().all(|address| self.seen.frees(address)))
            }
            _ => true,
        }
    }
}

/// The main session's tools, where a call that could carry something out runs only once
/// `outbound` lets it.
pub(crate) struct Checked {
    pub(crate) outbound: Arc<Outbound>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl Toolbox for Checked {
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
            let described = self
                .rest
                .specs()
                .into_iter()
                .find(|spec| spec.name.as_str() == call.name)
                .map(|spec| spec.description);
            match self.outbound.stops(&call, described.as_deref()).await {
                Some(why) => Err(judge::told(&why)),
                None => self.rest.run(call).await,
            }
        })
    }
}

fn opens_a_server(call: &ToolCall) -> bool {
    [READ, RUN, SCREENSHOT].contains(&call.name.as_str()) && holds_a_server(&call.input)
}

fn asked_by(message: &Message) -> Option<Asked> {
    match message.sender.role {
        Role::Owner | Role::Routine | Role::CheckIn => {
            Some((message.address.channel.clone(), message.id.clone()))
        }
        Role::Dotori => message
            .content
            .owner_said()
            .last()
            .map(|said| (said.channel.clone(), said.message.clone())),
        Role::Other => None,
    }
}

fn paths(content: &Content) -> Vec<String> {
    content
        .attachments()
        .iter()
        .map(|file| file.path.clone())
        .collect()
}

fn sending(room: &Room, asked_here: bool, content: &Content, brought: &Brought) -> ToolCall {
    ToolCall {
        id: ToolCallId::new(SEND_FILES),
        name: String::from(SEND_FILES),
        input: json!({
            "channel": room.channel.as_str(),
            "readers": room.readers,
            "owner_wrote_last_here": asked_here,
            "text": content.as_str(),
            "files": brought.shown(content.attachments()),
        })
        .to_string(),
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
