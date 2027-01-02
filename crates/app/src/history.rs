//! The conversation windows show when dotori starts again, read back from the raw record: what
//! the owner said, what dotori answered, the traffic of the other channels, and the cards of the
//! calls that waited for the owner with what came of them, each at the time it was recorded. A card
//! the record keeps still waits; one from a dotori that kept none lapsed.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use dotori_connectors::channel::DECISION;
use dotori_connectors::channel::app::APP;
use dotori_connectors::channel::slack::OWNER_DIRECT;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::conversation::Action;
use dotori_core::conversation::AskedCard;
use dotori_core::conversation::CardStep;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::record::Record;
use dotori_core::runtime::shown_though_unsent;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_link::quote::QuoteForm;
use dotori_link::window::JobRan;
use dotori_link::window::ToWindow;
use dotori_memory::Memory;

use crate::confirm::CLOSED;
use crate::confirm::DECLINED;
use crate::confirm::told_about;
use crate::confirm::waited;
use crate::delegated;
use crate::forget;
use crate::forget::FORGET;
use crate::silent_ends;
use crate::worded::outcome::ran_face;

/// How many of the last lines windows are shown after a start.
pub(crate) const SHOWN: usize = 200;

/// The last `SHOWN` lines per topic a window would have shown for `records`.
pub(crate) fn lines_by_topic(records: &[Record]) -> BTreeMap<Option<String>, Vec<ToWindow>> {
    let mut grouped: BTreeMap<Option<String>, Vec<Record>> = BTreeMap::new();
    for record in records {
        grouped
            .entry(record.topic.clone())
            .or_default()
            .push(record.clone());
    }
    grouped
        .into_iter()
        .map(|(topic, group)| (topic, lines(&group)))
        .collect()
}

/// The last `SHOWN` lines a window would have shown for `records`.
pub(crate) fn lines(records: &[Record]) -> Vec<ToWindow> {
    let mut threads: HashMap<ThreadRef, Address> = HashMap::new();
    let mut lines: Vec<Option<ToWindow>> = Vec::new();
    let mut said: Vec<(ThreadRef, &str, usize)> = Vec::new();
    let mut called: HashMap<&ToolCallId, &ToolCall> = HashMap::new();
    let mut ahead: HashMap<&ToolCallId, Vec<usize>> = HashMap::new();
    let mut asked: Vec<(&ToolCallId, usize)> = Vec::new();
    let mut handed: Vec<(&SubSessionSpec, usize)> = Vec::new();
    let mut cards: HashMap<&str, usize> = HashMap::new();
    let entries: Vec<&Entry> = records.iter().map(|record| &record.entry).collect();
    let silent = silent_ends::ends(&entries);
    let mut kept: HashMap<&ToolCallId, &AskedCard> = HashMap::new();
    let mut answered: HashSet<u64> = HashSet::new();
    for (n, record) in records.iter().enumerate() {
        let at = millis(record);
        match &record.entry {
            Entry::Heard { thread, message } if message.address.channel.as_str() == DECISION => {
                threads
                    .entry(*thread)
                    .or_insert_with(|| message.address.clone());
                let text = message.content.as_str();
                let place = message.address.place.as_str();
                let card = told_about(&message.id).and_then(|(card, call)| {
                    let n = match call {
                        Some(call) => asked.iter().rposition(|(id, _)| **id == call)?,
                        None => asked.iter().position(|(_, line)| {
                            matches!(&lines[*line], Some(ToWindow::Ask { tool, .. }) if tool == place)
                        })?,
                    };
                    Some((card, asked.remove(n).1))
                });
                let Some((card, line)) = card else {
                    lines.push(Some(ToWindow::Traffic {
                        channel: String::from(DECISION),
                        place: place.to_owned(),
                        who: message.sender.name.clone(),
                        text: text.to_owned(),
                        files: Vec::new(),
                        at,
                        came: None,
                        before_card: false,
                    }));
                    continue;
                };
                if let Some(ToWindow::Ask { id, .. }) = &mut lines[line] {
                    *id = card;
                }
                if text.starts_with(CLOSED) {
                    lines.push(Some(ToWindow::Lapsed { id: card }));
                    continue;
                }
                if !answered.contains(&card) {
                    lines.push(Some(ToWindow::Decided {
                        id: card,
                        ok: text != DECLINED,
                    }));
                }
                lines.push(Some(ToWindow::Ran {
                    id: card,
                    text: text.to_owned(),
                    face: Some(ran_face(place, text)),
                }));
            }
            Entry::ToolReturned {
                call,
                result: Ok(returned),
            } if waited(returned) => {
                let Some(asking) = called.get(call) else {
                    continue;
                };
                for line in ahead.remove(call).unwrap_or_default() {
                    if let Some(
                        ToWindow::Reply { before_card, .. } | ToWindow::Traffic { before_card, .. },
                    ) = &mut lines[line]
                    {
                        *before_card = true;
                    }
                }
                asked.push((call, lines.len()));
                let card = kept.get(call);
                let asking = card.map_or(*asking, |card| &card.call);
                lines.push(Some(ToWindow::Ask {
                    id: card.map_or(0, |card| card.card),
                    tool: asking.name.clone(),
                    input: asking.input.clone(),
                    at,
                    face: Some(crate::asked::face(
                        &asking.name,
                        &asking.input,
                        card.and_then(|card| card.runs_on.as_deref()),
                    )),
                }));
            }
            Entry::Card(CardStep::Asked(card)) => {
                kept.insert(&card.call.id, card);
            }
            Entry::Card(CardStep::Answered { card, ok, .. }) => {
                let shown = lines
                    .iter()
                    .any(|line| matches!(line, Some(ToWindow::Ask { id, .. }) if id == card));
                if shown && answered.insert(*card) {
                    lines.push(Some(ToWindow::Decided { id: *card, ok: *ok }));
                }
            }
            Entry::Heard { thread, message } => {
                threads
                    .entry(*thread)
                    .or_insert_with(|| message.address.clone());
                lines.push(Some(heard(message, at)));
            }
            Entry::SubSessionReturned {
                spec, outcome, ran, ..
            } => {
                if let Some(n) = handed.iter().position(|(handed, _)| *handed == spec) {
                    let (_, line) = handed.remove(n);
                    if let Some(ToWindow::Job {
                        ended, ran: shown, ..
                    }) = &mut lines[line]
                    {
                        *ended = Some(delegated::end(at, outcome));
                        if let Some(ran) = ran {
                            *shown = Some(JobRan::of(ran));
                        }
                    }
                }
            }
            Entry::Acted { actions, .. } => {
                let mut words = Vec::new();
                for action in actions {
                    if let Action::Delegate(spec) = action {
                        if spec.job.is_some() && spec.session.is_none() {
                            continue;
                        }
                        let card_id = spec.card_id();
                        if spec.job.is_some()
                            && !card_id.is_empty()
                            && let Some(&line) = cards.get(card_id)
                        {
                            handed.push((spec, line));
                            if let Some(ToWindow::Job {
                                title,
                                brief,
                                ended,
                                ..
                            }) = &mut lines[line]
                            {
                                if !spec.title.is_empty() {
                                    *title = spec.title.clone();
                                }
                                *brief = spec.brief.clone();
                                *ended = None;
                            }
                            continue;
                        }
                        let line = lines.len();
                        handed.push((spec, line));
                        if !card_id.is_empty() {
                            cards.insert(card_id, line);
                        }
                        lines.push(Some(ToWindow::Job {
                            id: if card_id.is_empty() {
                                format!("recorded-{line}")
                            } else {
                                card_id.to_owned()
                            },
                            title: spec.title.clone(),
                            brief: spec.brief.clone(),
                            at,
                            ended: None,
                            ran: None,
                        }));
                        continue;
                    }
                    let Action::Say {
                        thread,
                        content,
                        privately,
                    } = action
                    else {
                        if let Action::UseTool(call) = action {
                            called.insert(&call.id, call);
                            ahead.insert(&call.id, words.clone());
                        }
                        continue;
                    };
                    let Some(address) = threads.get(thread) else {
                        continue;
                    };
                    if let Some(line) = told(address, content, *privately, at) {
                        said.push((*thread, content.as_str(), lines.len()));
                        words.push(lines.len());
                        lines.push(Some(line));
                    }
                }
            }
            Entry::ModelFailed { failure, detail } => lines.push(Some(ToWindow::ModelFailed {
                failure: *failure,
                detail: detail.clone(),
                at,
            })),
            Entry::DeliveryFailed {
                thread,
                text,
                detail,
            } => {
                if !threads
                    .get(thread)
                    .is_some_and(|address| shown_unsent(address, detail))
                    && let Some(n) = said
                        .iter()
                        .rposition(|(to, words, _)| to == thread && *words == text.as_str())
                {
                    let (_, _, line) = said.remove(n);
                    lines[line] = None;
                }
            }
            _ => {}
        }
        for (_, address) in silent.iter().filter(|(end, _)| *end == n) {
            let words = silent_ends::line(None, address);
            lines.push(Some(ToWindow::Traffic {
                channel: address.channel.as_str().to_owned(),
                place: address.place.as_str().to_owned(),
                who: words.who,
                text: words.text,
                files: words.files,
                at,
                came: None,
                before_card: words.before_card,
            }));
        }
    }
    for (_, line) in asked {
        let card = u64::try_from(line).unwrap_or(u64::MAX);
        match &mut lines[line] {
            Some(ToWindow::Ask { id, .. }) if *id == 0 => *id = card,
            _ => continue,
        }
        lines.push(Some(ToWindow::Lapsed { id: card }));
    }
    let mut lines: Vec<ToWindow> = lines.into_iter().flatten().collect();
    let skip = lines.len().saturating_sub(SHOWN);
    lines.split_off(skip)
}

/// Puts back what the card of a call that erases memory shows of it, while the card waits.
pub(crate) async fn with_words(line: &mut ToWindow, store: &SqliteStore, memory: &Arc<Memory>) {
    let ToWindow::Ask {
        tool, input, face, ..
    } = line
    else {
        return;
    };
    if tool != FORGET {
        return;
    }
    let call = ToolCall {
        id: ToolCallId::new(""),
        name: tool.clone(),
        input: input.clone(),
    };
    *input = forget::with_words(store, memory, call).await.input;
    let pc = face.take().and_then(|face| face.pc);
    *face = Some(crate::asked::face(tool, input, pc.as_deref()));
}

/// The line of a message heard at `at`: the owner's own in the app, or traffic of its channel.
pub(crate) fn heard(message: &Message, at: i64) -> ToWindow {
    let text = message.content.as_str().to_owned();
    if message.address.channel.as_str() == APP {
        ToWindow::Owner {
            text,
            files: message.content.paths(),
            quote: message.content.quote().map(QuoteForm::of),
            at,
        }
    } else {
        ToWindow::Traffic {
            channel: message.address.channel.as_str().to_owned(),
            place: message.address.place.as_str().to_owned(),
            who: message.sender.name.clone(),
            text,
            files: message.content.traffic_files(&message.address.channel),
            at,
            came: None,
            before_card: false,
        }
    }
}

/// The line of what dotori said to `address` at `at`, or nothing when it said nothing a window
/// shows.
pub(crate) fn told(
    address: &Address,
    content: &Content,
    privately: bool,
    at: i64,
) -> Option<ToWindow> {
    let text = content.as_str().to_owned();
    let blank = text.trim().is_empty();
    if address.channel.as_str() == APP {
        (!blank || !content.attachments().is_empty()).then(|| ToWindow::Reply {
            text,
            files: content.paths(),
            at,
            before_card: false,
        })
    } else {
        let files = content.traffic_files(&address.channel);
        (!blank || !files.is_empty()).then(|| ToWindow::Traffic {
            channel: address.channel.as_str().to_owned(),
            place: if privately {
                String::from(OWNER_DIRECT)
            } else {
                address.place.as_str().to_owned()
            },
            who: String::from("dotori"),
            text,
            files,
            at,
            came: None,
            before_card: false,
        })
    }
}

/// Whether words that did not reach `address`, for the reason `detail`, are shown all the same.
pub(crate) fn shown_unsent(address: &Address, detail: &str) -> bool {
    address.channel.as_str() != APP && shown_though_unsent(address, detail)
}

/// When `record` was made, in milliseconds since the Unix epoch.
pub(crate) fn millis(record: &Record) -> i64 {
    record
        .at
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "history.test.rs"]
mod tests;
