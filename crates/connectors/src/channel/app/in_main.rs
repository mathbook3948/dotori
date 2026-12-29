//! What the default conversation shows of the other topics: the cards that ask the owner for
//! something, with what dotori said ahead of each, so the owner can answer them all there, and
//! what a topic answered to a request the default conversation passed on. It is
//! read off each topic's own lines, so every PC finds the same whichever one showed the card.

use std::collections::HashMap;
use std::collections::VecDeque;

use dotori_link::window::ToWindow;

use super::TopicMeta;
use crate::channel::ANSWERED;
use crate::channel::PASSED_FROM_DEFAULT;
use crate::channel::TOPIC;

/// Whether the default conversation shows `event` of another topic too.
pub(super) fn shows(event: &ToWindow) -> bool {
    match event {
        ToWindow::Reply { before_card, .. } => *before_card,
        ToWindow::Traffic {
            before_card, who, ..
        } => who == "dotori" && (*before_card || answers(event)),
        ToWindow::Ask { .. }
        | ToWindow::Form { .. }
        | ToWindow::ModelFailed { .. }
        | ToWindow::Retried
        | ToWindow::Decided { .. }
        | ToWindow::Ran { .. }
        | ToWindow::Lapsed { .. }
        | ToWindow::FormClosed { .. } => true,
        _ => false,
    }
}

/// Whether `event` is what dotori answered in a topic to a request the default conversation
/// passed on.
pub(super) fn answers(event: &ToWindow) -> bool {
    matches!(
        event,
        ToWindow::Traffic { channel, place, who, .. }
            if channel == TOPIC && place.starts_with(PASSED_FROM_DEFAULT) && who == "dotori"
    )
}

/// Whether `event`, a line of the default conversation, is what dotori said about an answer it
/// shows there already.
pub(super) fn retells(event: &ToWindow) -> bool {
    matches!(
        event,
        ToWindow::Traffic { channel, place, who, .. }
            if channel == TOPIC && place.starts_with(ANSWERED) && who == "dotori"
    )
}

fn shown(lines: &VecDeque<String>) -> impl Iterator<Item = ToWindow> + '_ {
    lines
        .iter()
        .filter_map(|line| serde_json::from_str::<ToWindow>(line).ok())
        .filter(shows)
}

/// Whether the default conversation shows any of `lines` of another topic.
pub(super) fn any(lines: &VecDeque<String>) -> bool {
    shown(lines).next().is_some()
}

/// Whether what the default conversation shows of a topic changes when its lines `before` become
/// `after`.
pub(super) fn differ(before: &VecDeque<String>, after: &VecDeque<String>) -> bool {
    !shown(before).eq(shown(after))
}

fn from(topic: &TopicMeta, line: ToWindow) -> ToWindow {
    ToWindow::From {
        topic: topic.id.clone(),
        name: topic.name.clone(),
        line: Box::new(line),
    }
}

/// Whether the card `event` brings the words `before` it into the default conversation, which did
/// not show them on their own.
pub(super) fn brings(before: &ToWindow, event: &ToWindow) -> bool {
    matches!(event, ToWindow::Ask { .. } | ToWindow::Form { .. })
        && matches!(
            before,
            ToWindow::Reply {
                before_card: false,
                ..
            }
        )
}

/// The lines the default conversation shows once `topic` shows `event` after `before`, the line
/// it showed last.
pub(super) fn lines(
    topic: &TopicMeta,
    before: Option<&ToWindow>,
    event: &ToWindow,
) -> Vec<ToWindow> {
    let mut lines = Vec::new();
    if matches!(before, Some(ToWindow::ModelFailed { .. })) && *event != ToWindow::Retried {
        lines.push(from(topic, ToWindow::Retried));
    }
    if let Some(words) = before
        && brings(words, event)
    {
        lines.push(from(topic, words.clone()));
    }
    if shows(event) {
        lines.push(from(topic, event.clone()));
    }
    lines
}

struct Group {
    at: i64,
    waits: bool,
    lines: Vec<ToWindow>,
}

fn groups(topic: &TopicMeta, shown: &VecDeque<String>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut cards: HashMap<u64, usize> = HashMap::new();
    let mut failed: Option<usize> = None;
    let mut words: Option<usize> = None;
    let mut before = None;
    for event in shown
        .iter()
        .filter_map(|line| serde_json::from_str::<ToWindow>(line).ok())
    {
        for line in lines(topic, before.as_ref(), &event) {
            let ToWindow::From { line: inner, .. } = &line else {
                continue;
            };
            let settled = match inner.as_ref() {
                ToWindow::Decided { id, .. }
                | ToWindow::Ran { id, .. }
                | ToWindow::Lapsed { id }
                | ToWindow::FormClosed { id, .. } => Some(cards.get(id).copied()),
                ToWindow::Retried => Some(failed.take()),
                _ => None,
            };
            if let Some(group) = settled {
                if let Some(group) = group {
                    groups[group].waits = false;
                    groups[group].lines.push(line);
                }
                continue;
            }
            let (at, card) = match inner.as_ref() {
                ToWindow::Ask { id, at, .. } | ToWindow::Form { id, at, .. } => (*at, Some(*id)),
                ToWindow::ModelFailed { at, .. } => (*at, None),
                ToWindow::Reply { at, .. } | ToWindow::Traffic { at, .. } => {
                    let ahead = !matches!(
                        inner.as_ref(),
                        ToWindow::Traffic {
                            before_card: false,
                            ..
                        }
                    );
                    words = ahead.then_some(groups.len());
                    groups.push(Group {
                        at: *at,
                        waits: false,
                        lines: vec![line],
                    });
                    continue;
                }
                _ => continue,
            };
            let group = words.take().unwrap_or(groups.len());
            if group == groups.len() {
                groups.push(Group {
                    at,
                    waits: true,
                    lines: Vec::new(),
                });
            }
            groups[group].waits = true;
            groups[group].lines.push(line);
            match card {
                Some(id) => {
                    cards.insert(id, group);
                }
                None => failed = Some(group),
            }
        }
        before = Some(event);
    }
    groups
}

/// The lines of the default conversation with the cards of the topics `others` among them, each
/// where it was shown. A card from before its first line is left out unless it still waits.
pub(super) fn among<'a>(
    main: &VecDeque<String>,
    others: impl Iterator<Item = (&'a TopicMeta, &'a VecDeque<String>)>,
) -> Vec<String> {
    let first = main.iter().find_map(|line| super::backlog::at_of(line));
    let mut groups: Vec<Group> = others
        .flat_map(|(topic, shown)| groups(topic, shown))
        .filter(|group| group.waits || first.is_none_or(|first| group.at >= first))
        .collect();
    groups.sort_by_key(|group| group.at);
    let mut groups = groups.into_iter().peekable();
    let mut lines = Vec::with_capacity(main.len());
    let add = |group: Group, lines: &mut Vec<String>| {
        lines.extend(
            group
                .lines
                .iter()
                .filter_map(|line| serde_json::to_string(line).ok()),
        );
    };
    for line in main {
        if let Some(at) = super::backlog::at_of(line) {
            while let Some(group) = groups.next_if(|group| group.at < at) {
                add(group, &mut lines);
            }
        }
        lines.push(line.clone());
    }
    for group in groups {
        add(group, &mut lines);
    }
    lines
}
