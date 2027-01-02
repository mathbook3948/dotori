use crate::agent::effect::Effect;
use crate::agent::state::AgentState;
use crate::agent::unsent::shown_though_unsent;
use crate::channel::ChannelError;
use crate::channel::Traffic;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::message::Address;
use crate::message::Place;
use crate::message::TOPIC;

/// A delivery that is over, sent or not.
pub(super) struct Delivered {
    pub(super) thread: ThreadRef,
    pub(super) place: Place,
    pub(super) text: String,
    pub(super) files: Vec<String>,
    pub(super) before_card: bool,
}

pub(super) fn on_delivery_done(
    state: &mut AgentState,
    topic: Option<String>,
    delivered: Delivered,
    result: Result<(), ChannelError>,
) -> Vec<Effect> {
    let Delivered {
        thread,
        place,
        text,
        files,
        before_card,
    } = delivered;
    let app = state.wiring.app.clone();
    let ts = state.topic_mut(&topic);
    let address = ts.threads.resolve(thread).cloned();
    let shown = address.filter(|address| {
        address.channel != app
            && (!text.is_empty() || address.channel.as_str() == TOPIC)
            && result
                .as_ref()
                .err()
                .is_none_or(|error| shown_though_unsent(address, &error.detail))
    });
    if let Err(error) = result {
        ts.conversation.push(Entry::DeliveryFailed {
            thread,
            text: text.clone(),
            detail: error.detail,
        });
    }
    shown
        .map(|address| {
            Effect::Show(Traffic {
                topic,
                address: Address {
                    channel: address.channel,
                    place,
                },
                who: String::from("dotori"),
                text,
                files,
                before_card,
            })
        })
        .into_iter()
        .collect()
}

pub(super) fn on_channel_ended(
    state: &mut AgentState,
    channel: ChannelId,
    result: Result<(), ChannelError>,
) -> Vec<Effect> {
    state
        .topic_mut(&None)
        .conversation
        .push(Entry::ChannelEnded {
            channel,
            detail: result.err().map(|error| error.detail),
        });
    Vec::new()
}
