use crate::agent::effect::Effect;
use crate::agent::state::AgentState;
use crate::channel::ChannelError;
use crate::channel::Traffic;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::message::Address;
use crate::message::Place;

pub(super) fn on_delivery_done(
    state: &mut AgentState,
    thread: ThreadRef,
    place: Place,
    text: String,
    result: Result<(), ChannelError>,
) -> Vec<Effect> {
    match result {
        Ok(()) => match state.threads.resolve(thread) {
            Some(address) if address.channel != state.wiring.app && !text.is_empty() => {
                vec![Effect::Show(Traffic {
                    address: Address {
                        channel: address.channel.clone(),
                        place,
                    },
                    who: String::from("dotori"),
                    text,
                })]
            }
            _ => Vec::new(),
        },
        Err(error) => {
            state.conversation.push(Entry::DeliveryFailed {
                thread,
                text,
                detail: error.detail,
            });
            Vec::new()
        }
    }
}

pub(super) fn on_channel_ended(
    state: &mut AgentState,
    channel: ChannelId,
    result: Result<(), ChannelError>,
) -> Vec<Effect> {
    state.conversation.push(Entry::ChannelEnded {
        channel,
        detail: result.err().map(|error| error.detail),
    });
    Vec::new()
}
