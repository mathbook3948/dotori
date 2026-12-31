//! Where a channel's words go while it works on a request another channel passed on to it. The
//! model names a thread by its number, and each conversation numbers its own, so a number it
//! carries over from elsewhere can lead to the channel's own window, or nowhere. The one who
//! asked would then get no answer, so such words go back to the request.

use std::collections::HashMap;

use dotori_connectors::channel::DECISION;
use dotori_connectors::channel::TOPIC;
use dotori_connectors::channel::app::APP;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::message::Address;

use crate::silent_ends;
use crate::topics::TopicPlace;

/// Points what `actions`, a channel's reply to `conversation`, says to its own window at the
/// request it works on. Words beside a call only tell what comes next, so they stay. Once the
/// owner spoke in the channel, their window is a place to answer too, so only words that would end
/// the request without an answer are moved, with all that goes on from them. The
/// channel's window shows those as well.
pub(crate) fn settle(conversation: &[Entry], actions: &mut [Action]) {
    let addresses: HashMap<ThreadRef, &Address> = conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::Heard { thread, message } => Some((*thread, &message.address)),
            _ => None,
        })
        .collect();
    for action in actions.iter_mut() {
        if let Action::Say {
            thread, privately, ..
        } = action
            && addresses
                .get(thread)
                .is_some_and(|address| is_request(address))
        {
            *privately = false;
        }
    }
    let goes_on = actions
        .iter()
        .any(|action| !matches!(action, Action::Say { .. }));
    if goes_on {
        return;
    }
    let Some(request) = working_on(conversation).or_else(|| left_open(conversation, actions))
    else {
        return;
    };
    for action in actions {
        if let Action::Say {
            thread, privately, ..
        } = action
            && addresses
                .get(thread)
                .is_none_or(|address| answers_no_one_else(address))
        {
            *thread = request;
            *privately = false;
        }
    }
}

pub(crate) fn is_request(address: &Address) -> bool {
    address.channel.as_str() == TOPIC
        && matches!(
            TopicPlace::parse(address.place.as_str()),
            Some(TopicPlace::Request { .. })
        )
}

/// Whether what is heard from `address` goes on with the job at hand instead of asking for another.
pub(crate) fn follows_up(address: &Address) -> bool {
    address.channel.as_str() == DECISION
        || (address.channel.as_str() == TOPIC && !is_request(address))
}

fn answers_no_one_else(address: &Address) -> bool {
    address.channel.as_str() == APP || follows_up(address)
}

/// The thread of the job another topic passed here, while that is the job at hand.
pub(crate) fn working_on(conversation: &[Entry]) -> Option<ThreadRef> {
    let (thread, address) = conversation.iter().rev().find_map(|entry| match entry {
        Entry::Heard { thread, message } if !follows_up(&message.address) => {
            Some((*thread, &message.address))
        }
        _ => None,
    })?;
    is_request(address).then_some(thread)
}

fn left_open(conversation: &[Entry], actions: &[Action]) -> Option<ThreadRef> {
    let first = conversation
        .iter()
        .rposition(|entry| !matches!(entry, Entry::Acted { more: true, .. }))
        .map_or(0, |last| last + 1);
    let conversation = &conversation[..first];
    let address = silent_ends::left(conversation, actions).pop()?;
    conversation.iter().rev().find_map(|entry| match entry {
        Entry::Heard { thread, message } if message.address == address => Some(*thread),
        _ => None,
    })
}

#[cfg(test)]
#[path = "answer_place.test.rs"]
mod tests;
