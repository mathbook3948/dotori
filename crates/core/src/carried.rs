use std::ops::Range;

use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::MessageRef;
use crate::message::Attachment;

/// The context window, in tokens, of a model whose owner set none.
pub const DEFAULT_CONTEXT_WINDOW: u32 = 256_000;
/// The reply length, in tokens, counted for a model whose reply limit is not known.
pub const DEFAULT_REPLY_TOKENS: u32 = 16_000;

const PROMPT_AND_TOOLS_TOKENS: u32 = 30_000;
const LEAST_TOKENS: usize = 20_000;
/// The most pictures one request carries. Older ones past it are named but not shown.
pub const MOST_PICTURES: usize = 20;
const PICTURE_TOKENS: usize = 2_000;

/// How much of the conversation a request carries, and when a summary starts, all counted in
/// tokens and derived from the most a request carries. The tokens are estimated from the text on
/// the cautious side of the providers' tokenizers: an English word is one or two, a digit or a
/// mark one, and a Korean syllable or a Chinese character one and a half. The pictures a request
/// shows count too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    kept: usize,
}

impl Room {
    /// The room of [`DEFAULT_CONTEXT_WINDOW`] with a reply of [`DEFAULT_REPLY_TOKENS`].
    pub const DEFAULT: Room = Room::for_window(DEFAULT_CONTEXT_WINDOW, DEFAULT_REPLY_TOKENS);

    /// The room of a turn nobody asked for, which needs no more than what was said lately and is
    /// paid for in full, since the provider's cache has run out by then.
    pub(crate) const UNASKED: Room = Room { kept: 20_000 };

    /// This room, or `other` when that is smaller.
    pub(crate) fn at_most(self, other: Room) -> Room {
        Room {
            kept: self.kept.min(other.kept),
        }
    }

    /// The room a model's context window leaves after its reply and the reserve. In a small window
    /// the reply and the reserve take at most a quarter each, and the floor at most a quarter, so
    /// every window leaves room the model can take.
    pub const fn for_window(context_tokens: u32, output_tokens: u32) -> Room {
        let quarter = context_tokens / 4;
        let reply = if output_tokens < quarter {
            output_tokens
        } else {
            quarter
        };
        let reserve = if PROMPT_AND_TOOLS_TOKENS < quarter {
            PROMPT_AND_TOOLS_TOKENS
        } else {
            quarter
        };
        let free = (context_tokens - reply - reserve) as usize;
        let least = if LEAST_TOKENS < quarter as usize {
            LEAST_TOKENS
        } else {
            quarter as usize
        };
        Room {
            kept: if free > least { free } else { least },
        }
    }

    /// About how many tokens of the conversation a request carries at most.
    pub fn kept(self) -> usize {
        self.kept
    }

    /// How far the start of what is carried moves at a time, so the start of the conversation
    /// stays the same between most requests and the provider can reuse its cache.
    pub fn step(self) -> usize {
        (self.kept / 3).max(1)
    }

    /// How much of the conversation after the latest summary's message starts a new summary.
    pub(crate) fn summarize_at(self) -> usize {
        self.kept * 5 / 6
    }

    fn tail(self) -> usize {
        self.kept / 3
    }

    fn most(self) -> usize {
        self.kept
    }
}

const SMALL: usize = 100;

/// What a request carries of a conversation: the latest summary, if any, and the entries from
/// `start` on.
#[derive(Debug, PartialEq, Eq)]
pub struct Carried<'a> {
    pub summary: Option<&'a str>,
    pub start: usize,
    /// Whether entries after the summary, or after the start of the conversation when there is
    /// none, are left out.
    pub left_out: bool,
}

/// The latest summary starts what is carried at the message it names. A summary whose message is
/// gone, or not copied to this PC yet, leaves the whole conversation to cut. Past that start, a
/// conversation over `room.kept()` is cut the same way with or without a summary.
pub fn carried(conversation: &[Entry], room: Room) -> Carried<'_> {
    let summary = latest_summary(conversation);
    let base = summary
        .as_ref()
        .and_then(|latest| anchor(conversation, latest))
        .unwrap_or(0);
    let start = start(&conversation[base..], room) + base;
    Carried {
        summary: summary.map(|latest| latest.text),
        start,
        left_out: start > base,
    }
}

/// `conversation` for a turn nobody asked for, which began at `since`: what was said lately before
/// it, at most what `room` carries, with the latest summary in front. Of what tools gave before
/// it only the start stays, so the room goes to what was said.
pub(crate) fn lately(conversation: &[Entry], since: usize, room: Room) -> Vec<Entry> {
    let since = since.min(conversation.len());
    let (before, turn) = conversation.split_at(since);
    let entries: Vec<Entry> = before
        .iter()
        .map(shortened)
        .chain(turn.iter().cloned())
        .collect();
    let start = carried(&entries, room).start;
    let summary = latest_summary(&entries)
        .filter(|latest| latest.index < start)
        .map(|latest| entries[latest.index].clone());
    let moved = usize::from(summary.is_some());
    summary
        .into_iter()
        .chain(entries.into_iter().skip(start).map(|mut entry| {
            if let Entry::Acted { answered, .. } = &mut entry {
                *answered = answered.saturating_sub(start) + moved;
            }
            entry
        }))
        .collect()
}

const SHORTENED: usize = 300;

fn shortened(entry: &Entry) -> Entry {
    let cut = |text: &mut String| {
        if let Some((end, _)) = text.char_indices().nth(SHORTENED) {
            text.truncate(end);
            text.push('…');
        }
    };
    let mut entry = entry.clone();
    match &mut entry {
        Entry::ToolReturned {
            result: Ok(output), ..
        } => {
            cut(&mut output.text);
            output.attachments.clear();
        }
        Entry::ToolReturned {
            result: Err(error), ..
        } => cut(&mut error.detail),
        Entry::Acted { trace, .. } => *trace = None,
        _ => {}
    }
    entry
}

struct Latest<'a> {
    index: usize,
    kept: &'a MessageRef,
    text: &'a str,
}

fn latest_summary(conversation: &[Entry]) -> Option<Latest<'_>> {
    conversation
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, entry)| match entry {
            Entry::Summarized { kept, text } => Some(Latest {
                index,
                kept,
                text: text.as_str(),
            }),
            _ => None,
        })
}

fn anchor(conversation: &[Entry], latest: &Latest<'_>) -> Option<usize> {
    conversation[..latest.index].iter().rposition(|entry| {
        matches!(entry, Entry::Heard { message, .. }
            if message.address.channel == latest.kept.channel && message.id == latest.kept.id)
    })
}

/// What the next summary takes in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The summary so far, which the new one merges.
    pub(crate) previous: Option<String>,
    /// The entries to summarize.
    pub(crate) covered: Range<usize>,
    /// The message the new summary names, which stays word for word.
    pub(crate) kept: MessageRef,
    /// How much of the conversation after the latest summary's message there is.
    pub(crate) weight: usize,
}

/// Why a summary is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// The conversation after the latest summary's message grew past `Room::summarize_at`.
    Full,
    /// The conversation went quiet just before the provider's cache of it runs out. A summary
    /// then reads the conversation from the cache, while coming back later rewrites all of it.
    Quiet,
}

const CACHE_WRITE: usize = 125;
const CACHE_READ: usize = 10;
const OUTPUT: usize = 500;
const SUMMARY_TOKENS: usize = 8_000;
const QUIET_TAIL: usize = 10_000;
const COMES_BACK_ONE_IN: usize = 2;

fn pays_for_itself(total: usize, tail: usize) -> bool {
    let saved_on_return = CACHE_WRITE * total.saturating_sub(SUMMARY_TOKENS + tail);
    let spent = CACHE_READ * total + OUTPUT * SUMMARY_TOKENS;
    saved_on_return > COMES_BACK_ONE_IN * spent
}

/// A summary is due when the conversation after the latest summary's message passes
/// `room.summarize_at()`, or for a quiet conversation when it pays for itself. A quiet summary
/// reads the conversation from the cache (0.1 of the price) and writes about 8,000 tokens
/// (5 times the price). It saves writing the conversation to the cache again (1.25 times) less the
/// summary and the tail, but only if the owner comes back, which is taken to happen to one quiet
/// conversation in two. That message, or the summary itself when its message is gone, starts what is counted.
/// The new summary names the first message that leaves at most the tail after it, or the last
/// message when none does. A quiet summary keeps a shorter tail, as nothing is read in the
/// meantime.
pub(crate) fn plan(conversation: &[Entry], room: Room, reason: Reason) -> Option<Plan> {
    let latest = latest_summary(conversation);
    let base = match &latest {
        Some(latest) => anchor(conversation, latest).unwrap_or(latest.index),
        None => 0,
    };
    let weights = weights(&conversation[base..]);
    let total: usize = weights.iter().sum();
    if reason == Reason::Full && total <= room.summarize_at() {
        return None;
    }
    let tail = match reason {
        Reason::Full => room.tail(),
        Reason::Quiet => room.tail().min(QUIET_TAIL),
    };
    let mut before = 0;
    let mut cut = None;
    let mut cut_before = 0;
    for (index, weight) in (base..).zip(&weights) {
        let entry = &conversation[index];
        if index > base
            && let Entry::Heard { message, .. } = entry
        {
            cut = Some((index, message));
            cut_before = before;
            if total - before <= tail {
                break;
            }
        }
        before += weight;
    }
    let (cut, message) = cut?;
    if reason == Reason::Quiet && !pays_for_itself(total, total - cut_before) {
        return None;
    }
    let mut start = base;
    let mut covered = cut_before;
    while covered > room.most() && start < cut {
        covered -= weights[start - base];
        start += 1;
    }
    (start < cut).then(|| Plan {
        previous: latest.map(|latest| latest.text.to_owned()),
        covered: start..cut,
        kept: MessageRef::of(message),
        weight: total,
    })
}

fn start(conversation: &[Entry], room: Room) -> usize {
    let weights = weights(conversation);
    let total: usize = weights.iter().sum();
    if total <= room.kept {
        return 0;
    }
    let cut = (total - room.kept).div_ceil(room.step()) * room.step();
    let mut before = 0;
    let mut last_heard = 0;
    for (index, (entry, weight)) in conversation.iter().zip(&weights).enumerate() {
        if matches!(entry, Entry::Heard { .. }) {
            if before >= cut {
                return index;
            }
            last_heard = index;
        }
        before += weight;
    }
    last_heard
}

fn weights(conversation: &[Entry]) -> Vec<usize> {
    let mut left = MOST_PICTURES;
    let mut weights: Vec<usize> = conversation
        .iter()
        .rev()
        .map(|entry| {
            let shown = pictures(entry).min(left);
            left -= shown;
            weight(entry) + shown * PICTURE_TOKENS
        })
        .collect();
    weights.reverse();
    weights
}

/// The files `entry` brought: the ones the owner sent with a message, or the ones a tool made.
pub fn files_of(entry: &Entry) -> &[Attachment] {
    match entry {
        Entry::Heard { message, .. } => message.content.attachments(),
        Entry::ToolReturned {
            result: Ok(output), ..
        } => &output.attachments,
        _ => &[],
    }
}

/// The files `entry` names, the ones the model sent included, to say more exactly where each one
/// is.
pub fn every_file_mut(entry: &mut Entry) -> Vec<&mut Attachment> {
    match entry {
        Entry::Heard { message, .. } => message.content.attachments_mut().iter_mut().collect(),
        Entry::ToolReturned {
            result: Ok(output), ..
        } => output.attachments.iter_mut().collect(),
        Entry::Acted { actions, .. } => actions.iter_mut().flat_map(said_files_mut).collect(),
        Entry::Refused(action) => said_files_mut(action).iter_mut().collect(),
        _ => Vec::new(),
    }
}

fn said_files_mut(action: &mut Action) -> &mut [Attachment] {
    match action {
        Action::Say { content, .. } => content.attachments_mut(),
        _ => &mut [],
    }
}

fn pictures(entry: &Entry) -> usize {
    files_of(entry)
        .iter()
        .filter(|file| file.image.is_some())
        .count()
}

fn weight(entry: &Entry) -> usize {
    if matches!(entry, Entry::Summarized { .. }) {
        return 0;
    }
    SMALL
        + match entry {
            Entry::Heard { message, .. } => {
                tokens(message.content.as_str())
                    + message
                        .content
                        .owner_said()
                        .iter()
                        .map(|said| tokens(&said.text))
                        .sum::<usize>()
                    + message
                        .content
                        .quote()
                        .map_or(0, |quote| tokens(quote.text()))
            }
            Entry::Acted { actions, trace, .. } => match trace {
                Some(trace) => tokens(&trace.data),
                None => actions
                    .iter()
                    .map(|action| match action {
                        Action::Say { content, .. } => tokens(content.as_str()),
                        Action::UseTool(call) => tokens(&call.input),
                        Action::Delegate(spec) => tokens(&spec.brief),
                    })
                    .sum(),
            },
            Entry::ToolReturned { result, .. } => match result {
                Ok(output) => tokens(&output.text) + output.next.as_deref().map_or(0, tokens),
                Err(error) => tokens(&error.detail) + error.next.as_deref().map_or(0, tokens),
            },
            Entry::SubSessionReturned { outcome, .. } => tokens(outcome.text()),
            Entry::DeliveryFailed { text, .. } | Entry::Unsent { text } => tokens(text),
            _ => 0,
        }
}

fn tokens(text: &str) -> usize {
    const QUARTERS: usize = 4;
    let mut quarters = 0;
    let mut letters = 0;
    let mut spaces = false;
    for c in text.chars() {
        quarters += match c {
            'a'..='z' if letters % 4 == 0 => QUARTERS,
            'a'..='z' => 0,
            ' ' if spaces => 1,
            ' ' => 0,
            '\0'..='\x7f' => QUARTERS,
            '\u{80}'..='\u{ffff}' => 6,
            _ => 4 * QUARTERS,
        };
        letters = if c.is_ascii_alphabetic() {
            letters + 1
        } else {
            0
        };
        spaces = c == ' ';
    }
    quarters.div_ceil(QUARTERS)
}

#[cfg(test)]
#[path = "carried.test.rs"]
mod tests;
