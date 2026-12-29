//! A turn that stopped with dotori: how the next start tells what was cut off, and goes on.

use crate::agent::event::Beside;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::sub_session::SubSessionOutcome;
use crate::tool::Told;
use crate::tool::ToolCall;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;
use crate::tool::Toolbox;

/// What the model reads for a call dotori stopped in the middle of.
pub(crate) const CUT_OFF_CALL: &str = "dotori stopped while this call ran, so it is not known \
    whether it was done, and it may still be under way.";

/// How the model goes on after a call dotori stopped in the middle of.
pub(crate) const AFTER_A_CUT_OFF_CALL: &str = "Do not make it again unless you first \
    check and find that it was not done. If you cannot check, tell the owner what may or may not \
    have been done and leave it at that. Only a call that just reads can simply be made again.";

pub(crate) const HELD_AT_STOP: &str = "held back until the calls beside it were done, and dotori \
    stopped first";

pub(crate) const STOPS_DOTORI: &str = "dotori stopped again and again while the calls of this \
    turn ran";

/// Why words were not sent when the main session moved to another PC before they went out. The
/// model hears of them there and says them again.
pub const MOVED: &str = "the assistant moved to another PC before these words went out";

fn last_reply(conversation: &[Entry]) -> Option<(usize, &[Action], usize)> {
    conversation
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, entry)| match entry {
            Entry::Acted {
                actions, answered, ..
            } => Some((index, actions.as_slice(), *answered)),
            _ => None,
        })
}

/// What to add to a conversation whose last turn stopped in the middle: a result for each call of
/// the last reply that has none, and the words held back beside those calls as not sent.
pub(crate) fn cut_off(conversation: &[Entry], toolbox: &dyn Toolbox) -> Vec<Entry> {
    let Some((reply, actions, _)) = last_reply(conversation) else {
        return Vec::new();
    };
    let calls: Vec<&ToolCall> = actions.iter().filter_map(called).collect();
    let open: Vec<&ToolCall> = calls
        .iter()
        .copied()
        .filter(|call| {
            !conversation[reply..].iter().any(
                |entry| matches!(entry, Entry::ToolReturned { call: done, .. } if *done == call.id),
            )
        })
        .collect();
    if open.is_empty() {
        return Vec::new();
    }
    let mut cut: Vec<Entry> = open
        .into_iter()
        .map(|call| Entry::ToolReturned {
            call: call.id.clone(),
            result: Err(Told::happened(CUT_OFF_CALL)
                .next(AFTER_A_CUT_OFF_CALL)
                .into()),
        })
        .collect();
    let told = conversation[reply..].iter().any(
        |entry| matches!(entry, Entry::DeliveryFailed { detail, .. } if detail == HELD_AT_STOP),
    );
    if !told && let Some(from) = Beside::of(actions, toolbox).holds_from {
        cut.extend(actions[from..].iter().filter_map(|action| match action {
            Action::Say {
                thread, content, ..
            } => Some(Entry::DeliveryFailed {
                thread: *thread,
                text: content.as_str().to_owned(),
                detail: String::from(HELD_AT_STOP),
            }),
            _ => None,
        }));
    }
    cut
}

/// Whether the last turn stopped before the model had its say, by the same rule that calls the
/// model again while the agent runs.
pub(crate) fn owed(conversation: &[Entry], toolbox: &dyn Toolbox) -> bool {
    let reply = last_reply(conversation);
    let since = reply.map_or(0, |(index, _, _)| index + 1);
    for entry in conversation[since..].iter().rev() {
        let owed = match entry {
            Entry::Heard { .. } | Entry::Unsent { .. } => true,
            Entry::ModelFailed { .. } => return false,
            Entry::DeliveryFailed { detail, .. } => detail == MOVED,
            Entry::SubSessionReturned { outcome, .. } => !closed_before(outcome),
            Entry::ToolReturned { call, result } => made(conversation, call)
                .filter(|(index, _)| {
                    reply.is_some_and(|(last, _, _)| *index == last)
                        || (!is_cut_off(result) && was_cut_off(conversation, call))
                })
                .is_some_and(|(_, made)| match result {
                    Ok(output) => !output.waits_for_owner && !toolbox.waits_for_owner(made),
                    Err(error) => error.detail != CLOSED_BEFORE,
                }),
            _ => false,
        };
        if owed {
            return true;
        }
    }
    if reply
        .is_some_and(|(index, ..)| matches!(conversation[index], Entry::Acted { more: true, .. }))
    {
        return true;
    }
    reply.is_some_and(|(index, _, answered)| {
        conversation[answered.min(index)..index]
            .iter()
            .any(|entry| matches!(entry, Entry::SubSessionReturned { .. }))
    })
}

pub(super) fn called(action: &Action) -> Option<&ToolCall> {
    match action {
        Action::UseTool(call) => Some(call),
        _ => None,
    }
}

const CLOSED_BEFORE: &str = "stopped by a restart";
const JOBS_CLOSED_BEFORE: [&str; 2] = [
    CLOSED_BEFORE,
    "stopped: the main session stopped running on this PC",
];

fn closed_before(outcome: &SubSessionOutcome) -> bool {
    matches!(outcome, SubSessionOutcome::Failed(why) if JOBS_CLOSED_BEFORE.contains(&why.as_str()))
}

/// Whether all that is known of `call` is that dotori stopped while it ran.
pub(crate) fn still_unknown(conversation: &[Entry], call: &ToolCallId) -> bool {
    let Some((made, _)) = made(conversation, call) else {
        return false;
    };
    let mut results = conversation[made..].iter().filter_map(|entry| match entry {
        Entry::ToolReturned { call: done, result } if done == call => Some(result),
        _ => None,
    });
    matches!((results.next(), results.next()), (Some(result), None) if is_cut_off(result))
}

fn made<'a>(conversation: &'a [Entry], call: &ToolCallId) -> Option<(usize, &'a ToolCall)> {
    conversation
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, entry)| match entry {
            Entry::Acted { actions, .. } => actions
                .iter()
                .filter_map(called)
                .find(|made| made.id == *call)
                .map(|made| (index, made)),
            _ => None,
        })
}

fn is_cut_off(result: &Result<ToolOutput, ToolError>) -> bool {
    matches!(result, Err(error) if error.detail == CUT_OFF_CALL)
}

fn was_cut_off(conversation: &[Entry], call: &ToolCallId) -> bool {
    conversation.iter().any(
        |entry| matches!(entry, Entry::ToolReturned { call: done, result } if done == call && is_cut_off(result)),
    )
}

const CUTS: usize = 3;

/// Whether dotori stopped so often while the calls of this turn ran that a call may be what stops
/// it, so the turn goes on only when the owner asks again.
pub(crate) fn stops_dotori(conversation: &[Entry]) -> bool {
    let cut = conversation
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry, Entry::Heard { .. } | Entry::ModelFailed { .. }))
        .collect::<Vec<_>>()
        .split(|entry| matches!(entry, Entry::Acted { .. }))
        .filter(|since| {
            since.iter().any(|entry| {
                matches!(entry, Entry::ToolReturned { result: Err(error), .. }
                    if error.detail == CUT_OFF_CALL)
            })
        })
        .count();
    cut >= CUTS
}
