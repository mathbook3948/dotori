use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

use dotori_core::carried::MOST_PICTURES;
use dotori_core::carried::Room;
use dotori_core::carried::carried;
use dotori_core::carried::files_of;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::llm::Added;
use dotori_core::llm::Attached;
use dotori_core::llm::Branch;
use dotori_core::llm::ModelTrace;
use dotori_core::message::Attachment;
use dotori_core::tool::without_tag;
use dotori_mcp::browser::READ;
use dotori_mcp::browser::RUN;
use dotori_mcp::fetch::FETCH_URL;
use dotori_mcp::skills::headed;
use jiff::tz::TimeZone;
use serde_json::value::RawValue;

use crate::channel::DECISION;
use crate::llm::BRANCH_SUMMARY;
use crate::llm::files::Files;
use crate::llm::files::MOST_PICTURE_BYTES;
use crate::llm::files::Now;
use crate::llm::files::Picture;
use crate::llm::reply::DELEGATE;
use crate::llm::reply::SAY;
use crate::llm::reply::Trace;
use crate::llm::reply::Use;
use crate::llm::reply::with_done;

fn queued(thread: ThreadRef) -> String {
    format!(
        "Queued for delivery to thread {}. A failure arrives as a message of its own.",
        thread.get()
    )
}
const CALLED_AGAIN: &str = "You are called again now. If you said you would start something now \
                            and its call was never made, make it. Never make a call again for \
                            work that already runs, is scheduled, or waits for the owner. \
                            Otherwise send what is still to come, without repeating what went \
                            out. If that was all, call end_turn.";
const JOB_ANSWERS: &str = "Its result, or why it did not start, arrives as a message of its own.";
const WHY_ARRIVES: &str = "Why arrives as a message of its own.";
const LOST: &str = "No result was recorded for this call.";
const NOTHING_NEW: &str = "Nothing new has happened.";
const UNSENT: &str = "Only you saw this text from your last reply, because it was not sent \
                      with `say`. What you sent with `say` already went out, so do not send it \
                      again. If this text was meant for someone, send it with `say` now. If \
                      not, call end_turn, and do not tell anyone that there was nothing to send.";
const LEFT_OUT: &str = "<earlier_conversation_left_out>The start of this conversation is not \
                        shown, to keep it short. Search memory for what was said \
                        before.</earlier_conversation_left_out>";
const SUMMARY_INTRO: &str = "The start of this conversation is not shown, to keep it short. \
                             This is a summary of it. It is past context, not new requests, and \
                             newer messages win when they disagree. Search memory for the exact \
                             words. Do not say that you read a summary. Carry on as if you \
                             remembered it.";
const LEFT_OUT_AFTER_SUMMARY: &str = "<conversation_left_out>Some of the conversation after \
                                      this summary is not shown either, to keep it short. \
                                      Search memory for it.</conversation_left_out>";

const TOOL_OUTPUT: &str = "tool_output";
const CLIPPED_AT: usize = 2000;
const RETOLD_INTRO: &str = "This session starts in the middle of the conversation. Its earlier \
turns follow, with each call you made and its result. Those calls are done: do not make them again.";
const PICTURE_RETOLD: &str = "[An earlier picture, left out of this retelling.]";
const PICTURE_LEFT_OUT: &str = "This older picture is left out to keep the request small. \
     Ask the owner to send it again if you need to see it.";
const MADE_PICTURE_LEFT_OUT: &str = "This older picture is left out to keep the request small. \
     Take it again if you need to see it.";

const PICTURE_AWAY: &str = "You cannot see this picture now, because its PC is not reached or no \
     longer has it. It shows here once that PC gives it.";

/// The conversation as alternating turns, each reply placed right after what it answered.
#[derive(Debug, PartialEq)]
pub(crate) enum Turn {
    User(Vec<Part>),
    Assistant(Said),
}

/// User turns hold every tool result first, then notes, as both providers expect.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Result(Outcome),
    Note(String),
    /// A picture the owner sent, right after the message it came with.
    Image(Arc<Picture>),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) id: String,
    /// The tool that ran and gave this text, or `None` for words of dotori's own.
    pub(crate) from: Option<String>,
    pub(crate) text: String,
    pub(crate) failed: bool,
}

impl Outcome {
    /// The text the model reads. What a tool gave stands inside a tag it cannot close, so nothing
    /// in it reads as something dotori or the owner said after it.
    pub(crate) fn shown(&self) -> Cow<'_, str> {
        match &self.from {
            Some(from) => Cow::Owned(element(
                TOOL_OUTPUT,
                &[("from", from)],
                &without_tag(&self.text, TOOL_OUTPUT),
            )),
            None => Cow::Borrowed(&self.text),
        }
    }
}

/// One reply. `raw` is the provider's own content when the reply came from that provider,
/// so it is sent back unchanged. Otherwise the connector writes `calls` in its own form.
#[derive(Debug)]
pub(crate) struct Said {
    pub(crate) raw: Option<Box<RawValue>>,
    pub(crate) calls: Vec<Use>,
}

impl PartialEq for Said {
    fn eq(&self, other: &Self) -> bool {
        self.raw.as_ref().map(|raw| raw.get()) == other.raw.as_ref().map(|raw| raw.get())
            && self.calls == other.calls
    }
}

/// Each heard message is followed by what `attached` adds to it, in the same user turn. The line
/// that names a site's skill stays only on the first result carried that has it and on each one
/// where it changed. That depends on nothing after a result, so a longer conversation still starts
/// with the same turns, and once the first result is left out the next one shows the line.
pub(crate) fn build(
    conversation: &[Entry],
    attached: &[Attached],
    files: &Files,
    provider: &str,
    zone: &TimeZone,
    room: Room,
) -> Vec<Turn> {
    let builder = Builder {
        headers: Some(HashMap::new()),
        ..Builder::default()
    };
    write_all(builder, conversation, attached, files, provider, zone, room)
}

/// The conversation as [`build`] writes it, for a coding agent, which is sent only what is new and
/// keeps the rest itself. It may shorten what it keeps without a word to dotori, so every result
/// keeps the line that names a site's skill.
pub(crate) fn build_for_agent(
    conversation: &[Entry],
    attached: &[Attached],
    files: &Files,
    provider: &str,
    zone: &TimeZone,
    room: Room,
) -> Vec<Turn> {
    write_all(
        Builder::default(),
        conversation,
        attached,
        files,
        provider,
        zone,
        room,
    )
}

fn write_all(
    mut builder: Builder,
    conversation: &[Entry],
    attached: &[Attached],
    files: &Files,
    provider: &str,
    zone: &TimeZone,
    room: Room,
) -> Vec<Turn> {
    let carried = carried(conversation, room);
    let shown = shown(conversation, carried.start, files);
    match carried.summary {
        Some(summary) => {
            builder.notes.push(Part::Note(tagged(
                "earlier_conversation_summary",
                &[],
                &format!("{SUMMARY_INTRO}\n\n{summary}"),
            )));
            if carried.left_out {
                builder
                    .notes
                    .push(Part::Note(String::from(LEFT_OUT_AFTER_SUMMARY)));
            }
        }
        None if carried.left_out => builder.notes.push(Part::Note(String::from(LEFT_OUT))),
        None => {}
    }
    let earlier = earlier_files(&conversation[..carried.start], files.pc());
    builder.notes.extend(earlier.map(Part::Note));
    for index in order(conversation, carried.start) {
        let entry = &conversation[index];
        if matches!(entry, Entry::Unsent { .. }) && index + 1 < conversation.len() {
            continue;
        }
        builder.add(index, entry, provider, zone, files.pc());
        builder.files(index, entry, files, &shown);
        if let Entry::Heard { message, .. } = entry {
            let added = attached.iter().filter(|added| {
                added.message.channel == message.address.channel && added.message.id == message.id
            });
            builder.notes.extend(added.map(|added| {
                Part::Note(match added.kind {
                    Added::Memory => tagged("attached", &[], &added.text),
                    Added::Next => tagged("next", &[], &added.text),
                })
            }));
        }
    }
    builder.finish()
}

/// Every turn before the last told as one note, for a model that starts a new session in the
/// middle of the conversation. `None` when the last turn is the only one.
pub(crate) fn retold(turns: &[Turn]) -> Option<String> {
    let (_, earlier) = turns.split_last()?;
    if earlier.is_empty() {
        return None;
    }
    let mut told = Vec::new();
    for turn in earlier {
        match turn {
            Turn::User(parts) => told.extend(parts.iter().map(|part| match part {
                Part::Result(outcome) => result_note(outcome),
                Part::Note(text) => text.clone(),
                Part::Image(_) => String::from(PICTURE_RETOLD),
            })),
            Turn::Assistant(said) => told.extend(said.calls.iter().map(|call| {
                tagged(
                    "your_call",
                    &[("id", &call.id), ("tool", &call.name)],
                    &call.input,
                )
            })),
        }
    }
    Some(format!(
        "{RETOLD_INTRO}\n\n{}",
        element("earlier_turns", &[], &told.join("\n\n"))
    ))
}

fn unseen(picture: &Attachment, why: &str) -> Part {
    Part::Note(tagged(
        "picture_not_seen",
        &[("path", &picture.path)],
        &format!(
            "You have not seen this picture, because {why}. Do not describe it or guess what it \
             shows. If it matters, say that you could not see it."
        ),
    ))
}

/// A tool result as a note, for a model that does not hold the call it answers.
pub(crate) fn result_note(outcome: &Outcome) -> String {
    let mut attributes = vec![("id", outcome.id.as_str())];
    if let Some(from) = &outcome.from {
        attributes.push(("from", from));
    }
    if outcome.failed {
        attributes.push(("failed", "true"));
    }
    tagged("tool_result", &attributes, &outcome.text)
}

fn next_note(tool: &str, call: Option<&str>, next: &str) -> String {
    let mut attributes = vec![("after", tool)];
    if let Some(call) = call {
        attributes.push(("call", call));
    }
    tagged("next", &attributes, next)
}

/// The main conversation as [`build`] writes it, with the summary asked for at its end, so the
/// request starts with what the provider cached of the last one. `None` when the message the
/// summary stops before is not in the conversation.
pub(crate) fn branched(
    branch: &Branch,
    files: &Files,
    provider: &str,
    zone: &TimeZone,
    room: Room,
) -> Option<Vec<Turn>> {
    let request = &branch.request;
    let kept = request.conversation.iter().find(|entry| {
        matches!(entry, Entry::Heard { message, .. } if MessageRef::of(message) == branch.kept)
    })?;
    let mut turns = build(
        &request.conversation,
        &request.attached,
        files,
        provider,
        zone,
        room,
    );
    let ask = Part::Note(format!(
        "{BRANCH_SUMMARY}\n{}",
        note(kept, zone, files.pc())
    ));
    match turns.last_mut() {
        Some(Turn::User(parts)) => parts.push(ask),
        _ => turns.push(Turn::User(vec![ask])),
    }
    Some(turns)
}

fn order(conversation: &[Entry], start: usize) -> Vec<usize> {
    let mut replies: Vec<(usize, usize)> = conversation
        .iter()
        .enumerate()
        .skip(start)
        .filter_map(|(index, entry)| match entry {
            Entry::Acted { answered, .. } => Some(((*answered).clamp(start, index), index)),
            _ => None,
        })
        .collect();
    replies.sort();
    let mut replies = replies.into_iter().peekable();
    let mut order = Vec::with_capacity(conversation.len() - start);
    for (index, entry) in conversation.iter().enumerate().skip(start) {
        while let Some((_, reply)) = replies.next_if(|(answered, _)| *answered <= index) {
            order.push(reply);
        }
        if !matches!(entry, Entry::Acted { .. }) {
            order.push(index);
        }
    }
    order.extend(replies.map(|(_, reply)| reply));
    order
}

fn shown(conversation: &[Entry], start: usize, files: &Files) -> HashSet<(usize, usize)> {
    let mut shown = HashSet::new();
    let mut bytes = 0;
    for (index, entry) in conversation.iter().enumerate().skip(start).rev() {
        for (k, attachment) in files_of(entry).iter().enumerate().rev() {
            let Some(Now::Same(Some(picture))) = files.now(attachment) else {
                continue;
            };
            if shown.len() == MOST_PICTURES || bytes + picture.data.len() > MOST_PICTURE_BYTES {
                return shown;
            }
            bytes += picture.data.len();
            shown.insert((index, k));
        }
    }
    shown
}

#[derive(Default)]
struct Builder {
    turns: Vec<Turn>,
    expected: Vec<String>,
    results: HashMap<String, Outcome>,
    names: HashMap<String, String>,
    next: HashMap<String, String>,
    notes: Vec<Part>,
    headers: Option<HashMap<String, String>>,
}

impl Builder {
    fn without_known_header(&mut self, from: &str, text: String) -> String {
        if ![FETCH_URL, READ, RUN].contains(&from) {
            return text;
        }
        let (Some(headers), Some(found)) = (&mut self.headers, headed(&text)) else {
            return text;
        };
        if headers.get(found.name).map(String::as_str) == Some(found.header) {
            return found.text.to_owned();
        }
        headers.insert(found.name.to_owned(), found.header.to_owned());
        text
    }

    fn add(
        &mut self,
        index: usize,
        entry: &Entry,
        provider: &str,
        zone: &TimeZone,
        pc: Option<&str>,
    ) {
        match entry {
            Entry::Acted {
                actions,
                trace,
                more,
                ..
            } => self.reply(index, actions, trace.as_ref(), !more, provider),
            Entry::ToolReturned { call, result } => {
                let id = call.as_str();
                let (text, next, failed) = match result {
                    Ok(output) => (output.text.clone(), &output.next, false),
                    Err(error) => (error.detail.clone(), &error.next, true),
                };
                let from = self.names.get(id).cloned().unwrap_or_default();
                let text = self.without_known_header(&from, text);
                let next = next.as_ref().map(|next| next_note(&from, Some(id), next));
                if self.expected.iter().any(|expected| expected == id)
                    && !self.results.contains_key(id)
                {
                    self.results.insert(
                        id.to_owned(),
                        Outcome {
                            id: id.to_owned(),
                            from: Some(from),
                            text,
                            failed,
                        },
                    );
                    if let Some(next) = next {
                        self.next.insert(id.to_owned(), next);
                    }
                } else {
                    let mut attributes = vec![("id", id)];
                    if !from.is_empty() {
                        attributes.push(("from", &from));
                    }
                    self.notes
                        .push(Part::Note(tagged("late_tool_result", &attributes, &text)));
                    self.notes.extend(next.map(Part::Note));
                }
            }
            Entry::Summarized { .. } | Entry::Card(_) | Entry::Recalled { .. } => {}
            other => self.notes.push(Part::Note(note(other, zone, pc))),
        }
    }

    fn files(
        &mut self,
        index: usize,
        entry: &Entry,
        files: &Files,
        shown: &HashSet<(usize, usize)>,
    ) {
        let made = match entry {
            Entry::ToolReturned { .. } => true,
            Entry::Heard { message, .. } => message.address.channel.as_str() == DECISION,
            _ => false,
        };
        for (k, attachment) in files_of(entry).iter().enumerate() {
            match files.now(attachment) {
                Some(Now::Same(Some(picture))) if shown.contains(&(index, k)) => {
                    if made {
                        self.notes.push(Part::Note(file(attachment)));
                    }
                    self.notes.push(Part::Image(Arc::clone(picture)))
                }
                Some(Now::Same(Some(_)) | Now::LeftOut) => self.notes.push(Part::Note(tagged(
                    "picture_left_out",
                    &[("path", &attachment.path)],
                    if made { MADE_PICTURE_LEFT_OUT } else { PICTURE_LEFT_OUT },
                ))),
                Some(Now::Changed) => self.notes.push(Part::Note(tagged(
                    "file_changed",
                    &[("path", &attachment.path)],
                    if made {
                        "This file changed after the tool made it."
                    } else {
                        "This file changed after the owner sent it, so it may not be what they meant."
                    },
                ))),
                Some(Now::Gone) => self.notes.push(Part::Note(tagged(
                    "file_gone",
                    &[("path", &attachment.path)],
                    "This file is no longer there.",
                ))),
                Some(Now::Away) => self.notes.push(Part::Note(tagged(
                    "picture_away",
                    &[("path", &attachment.path)],
                    PICTURE_AWAY,
                ))),
                Some(Now::Unseen) => self.notes.push(unseen(attachment, "the model did not take it")),
                Some(Now::Same(None)) if attachment.image.is_some() => {
                    self.notes.push(unseen(attachment, "it could not be read"));
                }
                Some(Now::Same(None)) | None => {}
            }
        }
    }

    fn reply(
        &mut self,
        index: usize,
        actions: &[Action],
        trace: Option<&ModelTrace>,
        done_talking: bool,
        provider: &str,
    ) {
        let trace = trace
            .filter(|trace| trace.provider == provider)
            .and_then(|trace| serde_json::from_str::<Trace>(&trace.data).ok())
            .filter(|trace| trace.ids.len() == actions.len());
        let called_again = !done_talking && !trace.as_ref().is_some_and(Trace::of_an_agent);
        let mut calls = Vec::new();
        let mut done = Vec::new();
        for (k, action) in actions.iter().enumerate() {
            let id = match (&trace, action) {
                (Some(trace), _) => trace.ids[k].clone(),
                (None, Action::UseTool(call)) => call.id.as_str().to_owned(),
                (None, _) => format!("call_{index}_{k}"),
            };
            let (name, input) = match action {
                Action::Say {
                    thread,
                    content,
                    privately,
                } => {
                    done.push(Outcome {
                        id: id.clone(),
                        from: None,
                        text: if called_again {
                            format!("{} {CALLED_AGAIN}", queued(*thread))
                        } else {
                            queued(*thread)
                        },
                        failed: false,
                    });
                    let mut input =
                        serde_json::json!({ "thread": thread.get(), "text": content.as_str() });
                    if !content.attachments().is_empty() {
                        input["files"] = content
                            .attachments()
                            .iter()
                            .map(|file| match &file.pc {
                                Some(pc) => serde_json::json!({ "path": file.path, "pc": pc }),
                                None => serde_json::json!({ "path": file.path }),
                            })
                            .collect();
                    }
                    if *privately {
                        input["privately"] = serde_json::json!(true);
                    }
                    input["done"] = serde_json::json!(done_talking);
                    (String::from(SAY), input.to_string())
                }
                Action::Delegate(spec) => {
                    let refused = spec.job.is_some() && spec.session.is_none();
                    let text = match spec.card_id() {
                        job if refused => format!(
                            "Nothing started, as job `{job}` cannot be continued. {WHY_ARRIVES}"
                        ),
                        "" => format!("It is handed off. {JOB_ANSWERS}"),
                        job => format!("It is handed off as job `{job}`. {JOB_ANSWERS}"),
                    };
                    done.push(Outcome {
                        id: id.clone(),
                        from: None,
                        text,
                        failed: refused,
                    });
                    let mut input = serde_json::json!({ "title": spec.title });
                    input["brief"] = serde_json::json!(spec.brief);
                    if let Some(folder) = &spec.folder {
                        input["folder"] = serde_json::json!(folder);
                    }
                    if let Some(job) = &spec.job {
                        input["job"] = serde_json::json!(job);
                    }
                    (String::from(DELEGATE), input.to_string())
                }
                Action::UseTool(call) => (call.name.clone(), call.input.clone()),
            };
            calls.push(Use { id, name, input });
        }
        self.names.extend(
            calls
                .iter()
                .map(|call| (call.id.clone(), call.name.clone())),
        );
        let mut expected: Vec<String> = calls.iter().map(|call| call.id.clone()).collect();
        let raw = match trace {
            Some(trace) => {
                for rejected in trace.rejected {
                    expected.push(rejected.id.clone());
                    done.push(Outcome {
                        id: rejected.id,
                        from: None,
                        text: rejected.detail,
                        failed: !rejected.ended,
                    });
                }
                Some(with_done(trace.raw, done_talking))
            }
            None => None,
        };
        if raw.is_none() && calls.is_empty() {
            return;
        }
        self.flush();
        self.expected = expected;
        for outcome in done {
            self.results.insert(outcome.id.clone(), outcome);
        }
        if self.turns.is_empty() {
            self.turns
                .push(Turn::User(vec![Part::Note(String::from(NOTHING_NEW))]));
        }
        self.turns.push(Turn::Assistant(Said { raw, calls }));
    }

    fn flush(&mut self) {
        let mut next = Vec::new();
        let mut parts: Vec<Part> = self
            .expected
            .drain(..)
            .map(|id| {
                next.extend(self.next.remove(&id).map(Part::Note));
                let outcome = self.results.remove(&id);
                Part::Result(outcome.unwrap_or(Outcome {
                    id,
                    from: None,
                    text: String::from(LOST),
                    failed: true,
                }))
            })
            .collect();
        parts.append(&mut next);
        parts.append(&mut self.notes);
        if parts.is_empty() {
            return;
        }
        match self.turns.last_mut() {
            Some(Turn::User(earlier)) => earlier.extend(parts),
            _ => self.turns.push(Turn::User(parts)),
        }
    }

    fn finish(mut self) -> Vec<Turn> {
        self.flush();
        if matches!(self.turns.last(), None | Some(Turn::Assistant(_))) {
            self.turns
                .push(Turn::User(vec![Part::Note(String::from(NOTHING_NEW))]));
        }
        self.turns
    }
}

mod earlier;
mod markup;
mod notes;
mod summaries;

use earlier::earlier_files;
use markup::element;
use markup::file;
use markup::tagged;
use notes::note;
pub(crate) use summaries::summary_input;

#[cfg(test)]
#[path = "transcript.test.rs"]
mod tests;
