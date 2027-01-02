use dotori_core::carried::Room;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::tool::ToolCallId;
use jiff::tz::TimeZone;

use super::markup::body;
use super::markup::clip;
use super::markup::clip_to;
use super::markup::element;
use super::markup::tagged;
use super::notes::away;
use super::notes::note;
use super::notes::resets;
use super::notes::sub_session_result;
use super::order;

/// What a summary is asked to merge, as plain text with each entry as a block of its own. The
/// model's thinking and its raw replies are left out.
pub(crate) fn summary_input(
    previous: Option<&str>,
    conversation: &[Entry],
    zone: &TimeZone,
    room: Room,
) -> String {
    let kept = room.kept();
    let previous = previous.map(|text| clip_to(text, kept / 2));
    let previous_chars = previous.as_deref().map_or(0, |text| text.chars().count());
    let budget = kept.saturating_sub(previous_chars);
    let mut blocks: Vec<String> = order(conversation, 0)
        .into_iter()
        .flat_map(|index| summary_blocks(conversation, &conversation[index], zone))
        .collect();
    let blocks = trim_blocks(&mut blocks, budget);
    let mut input = String::new();
    if let Some(previous) = previous {
        input.push_str(&tagged("previous_summary", &[], &previous));
        input.push_str("\n\n");
    }
    input.push_str(&format!(
        "<conversation>\n{}\n</conversation>",
        blocks.join("\n\n")
    ));
    input
}

fn trim_blocks(blocks: &mut [String], budget: usize) -> &[String] {
    if blocks.is_empty() {
        return blocks;
    }
    let lengths: Vec<usize> = blocks.iter().map(|block| block.chars().count()).collect();
    let mut total: usize = lengths.iter().sum::<usize>() + 2 * (blocks.len() - 1);
    let mut start = 0;
    while total > budget && start + 1 < blocks.len() {
        total -= lengths[start] + 2;
        start += 1;
    }
    if total > budget {
        blocks[start] = clip_to(&blocks[start], budget.max(1)).into_owned();
    }
    &blocks[start..]
}

fn summary_blocks(conversation: &[Entry], entry: &Entry, zone: &TimeZone) -> Vec<String> {
    match entry {
        Entry::Acted { actions, .. } => actions.iter().map(summary_action).collect(),
        Entry::ToolReturned { call, result } => {
            let mut attributes = Vec::new();
            if let Some(name) = tool_named(conversation, call) {
                attributes.push(("tool", name));
            }
            let (body, failed) = match result {
                Ok(output) => (&output.text, false),
                Err(error) => (&error.detail, true),
            };
            if failed {
                attributes.push(("failed", "true"));
            }
            vec![tagged("tool_result", &attributes, &clip(body))]
        }
        Entry::SubSessionReturned { spec, outcome, .. } => {
            let (status, text) = sub_session_result(outcome);
            let resets = resets(outcome, zone);
            let mut attributes = vec![("title", spec.title.as_str()), ("status", status)];
            if let Some(resets) = &resets {
                attributes.push(("resets", resets));
            }
            vec![tagged("sub_session", &attributes, &clip(text))]
        }
        Entry::SubSessionAway { spec, pc } => vec![away(spec, pc)],
        Entry::Refused(Action::UseTool(call)) => {
            vec![tagged(
                "not_run",
                &[("tool", &call.name)],
                &clip(&call.input),
            )]
        }
        Entry::Refused(Action::Delegate(spec)) => vec![tagged(
            "not_started",
            &[("title", &spec.title)],
            &clip(&spec.brief),
        )],
        Entry::Summarized { .. }
        | Entry::Unsent { .. }
        | Entry::Card(_)
        | Entry::Recalled { .. } => Vec::new(),
        other => vec![note(other, zone, None)],
    }
}

fn summary_action(action: &Action) -> String {
    match action {
        Action::Say {
            thread,
            content,
            privately,
        } => {
            let thread = thread.get().to_string();
            let mut attributes = vec![("thread", thread.as_str())];
            if *privately {
                attributes.push(("privately", "true"));
            }
            element("dotori_said", &attributes, &body(content))
        }
        Action::UseTool(call) => tagged("dotori_used", &[("tool", &call.name)], &clip(&call.input)),
        Action::Delegate(spec) => tagged(
            "dotori_delegated",
            &[("title", &spec.title)],
            &clip(&spec.brief),
        ),
    }
}

fn tool_named<'a>(conversation: &'a [Entry], call: &ToolCallId) -> Option<&'a str> {
    conversation.iter().find_map(|entry| match entry {
        Entry::Acted { actions, .. } => actions.iter().find_map(|action| match action {
            Action::UseTool(used) if used.id == *call => Some(used.name.as_str()),
            _ => None,
        }),
        _ => None,
    })
}
