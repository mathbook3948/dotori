//! A turn that stopped with dotori: how the next start tells what was cut off, and goes on.

use crate::agent::event::Beside;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::sub_session::SubSessionOutcome;
use crate::tool::Running;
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

/// What the model reads for a call that goes on while the owner is answered.
pub(crate) const STILL_RUNS: &str = "the owner wrote while this call ran, and it still runs.";

/// How the model goes on beside a call that still runs.
pub(crate) const BESIDE_A_RUNNING_CALL: &str = "Answer the owner now. What comes of this call \
    arrives later as another result of it, so do not make it again.";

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
    let unknown = |call: ToolCallId| Entry::ToolReturned {
        call,
        result: Err(Told::happened(CUT_OFF_CALL)
            .next(AFTER_A_CUT_OFF_CALL)
            .into()),
    };
    let mut cut: Vec<Entry> = running_beside(conversation)
        .into_iter()
        .map(unknown)
        .collect();
    let calls: Vec<&ToolCall> = actions.iter().filter_map(Action::tool_call).collect();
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
        return cut;
    }
    cut.extend(open.into_iter().map(|call| unknown(call.id.clone())));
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

fn running_beside(conversation: &[Entry]) -> Vec<ToolCallId> {
    let mut running: Vec<ToolCallId> = Vec::new();
    for entry in conversation {
        let Entry::ToolReturned { call, result } = entry else {
            continue;
        };
        running.retain(|open| open != call);
        if still_runs(result) {
            running.push(call.clone());
        }
    }
    running
}

/// Whether the last turn stopped before the model had its say, by the same rule that calls the
/// model again while the agent runs. What the first `settled` entries left open is over and owes
/// nothing.
pub(crate) fn owed(conversation: &[Entry], settled: usize, toolbox: &dyn Toolbox) -> bool {
    let reply = last_reply(conversation);
    let since = reply.map_or(0, |(index, _, _)| index + 1);
    let settled = settled.min(conversation.len());
    for entry in conversation[since.max(settled)..].iter().rev() {
        let owed = match entry {
            Entry::Heard { .. } | Entry::SubSessionAway { .. } | Entry::Unsent { .. } => true,
            Entry::ModelFailed { .. } => return false,
            Entry::DeliveryFailed { detail, .. } => detail == MOVED,
            Entry::SubSessionReturned { outcome, .. } => !closed_before(outcome),
            Entry::ToolReturned { call, result } => made(conversation, call)
                .filter(|(index, _)| *index >= settled)
                .filter(|(index, _)| {
                    reply.is_some_and(|(last, _, _)| *index == last)
                        || (!is_cut_off(result) && came_late(conversation, call))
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
    let reply = reply.filter(|(index, _, _)| *index >= settled);
    if reply
        .is_some_and(|(index, ..)| matches!(conversation[index], Entry::Acted { more: true, .. }))
    {
        return true;
    }
    reply.is_some_and(|(index, _, answered)| {
        conversation[answered.max(settled).min(index)..index]
            .iter()
            .any(|entry| {
                matches!(
                    entry,
                    Entry::SubSessionReturned { .. }
                        | Entry::SubSessionAway { .. }
                        | Entry::ToolReturned { .. }
                )
            })
    })
}

/// Why a job that no turn goes on after ended.
pub(crate) const CLOSED_BEFORE: &str = "stopped by a restart";
const JOBS_CLOSED_BEFORE: [&str; 2] = [
    CLOSED_BEFORE,
    "stopped: the main session stopped running on this PC",
];

fn closed_before(outcome: &SubSessionOutcome) -> bool {
    matches!(outcome, SubSessionOutcome::Failed(why) if JOBS_CLOSED_BEFORE.contains(&why.as_str()))
}

/// Whether more may come of `call`: all that is known of it is that dotori stopped while it ran,
/// or that it left something running.
pub(crate) fn still_unknown(conversation: &[Entry], call: &ToolCallId) -> bool {
    last_result(conversation, call).is_some_and(|result| !is_last(result))
}

/// The latest result of `call` in `conversation`.
pub(crate) fn last_result<'a>(
    conversation: &'a [Entry],
    call: &ToolCallId,
) -> Option<&'a Result<ToolOutput, ToolError>> {
    let (made, _) = made(conversation, call)?;
    conversation[made..]
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::ToolReturned { call: done, result } if done == call => Some(result),
            _ => None,
        })
}

/// What the calls of `conversation` left running and no end is known of, each with its call.
pub(crate) fn left_running(conversation: &[Entry]) -> Vec<(ToolCallId, Running)> {
    let mut left: Vec<(ToolCallId, Running)> = Vec::new();
    for entry in conversation {
        let Entry::ToolReturned { call, result } = entry else {
            continue;
        };
        left.retain(|(open, _)| open != call);
        if let Ok(output) = result
            && let Some(running) = &output.running
        {
            left.push((call.clone(), running.clone()));
        }
    }
    left
}

pub(crate) fn made<'a>(
    conversation: &'a [Entry],
    call: &ToolCallId,
) -> Option<(usize, &'a ToolCall)> {
    conversation
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, entry)| match entry {
            Entry::Acted { actions, .. } => actions
                .iter()
                .filter_map(Action::tool_call)
                .find(|made| made.id == *call)
                .map(|made| (index, made)),
            _ => None,
        })
}

pub(super) fn is_cut_off(result: &Result<ToolOutput, ToolError>) -> bool {
    matches!(result, Err(error) if error.detail == CUT_OFF_CALL)
}

fn still_runs(result: &Result<ToolOutput, ToolError>) -> bool {
    matches!(result, Err(error) if error.detail == STILL_RUNS)
}

fn is_last(result: &Result<ToolOutput, ToolError>) -> bool {
    !is_cut_off(result)
        && !still_runs(result)
        && !matches!(result, Ok(output) if output.running.is_some())
}

/// Whether a result of `call` in `conversation` left more to come, so one after it came late.
pub(crate) fn came_late(conversation: &[Entry], call: &ToolCallId) -> bool {
    conversation.iter().any(
        |entry| matches!(entry, Entry::ToolReturned { call: done, result } if done == call && !is_last(result)),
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
