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
    topic: Option<String>,
    thread: ThreadRef,
    place: Place,
    text: String,
    before_card: bool,
    result: Result<(), ChannelError>,
) -> Vec<Effect> {
    let app = state.wiring.app.clone();
    let ts = state.topic_mut(&topic);
    match result {
        Ok(()) => match ts.threads.resolve(thread) {
            Some(address) if address.channel != app && !text.is_empty() => {
                vec![Effect::Show(Traffic {
                    topic,
                    address: Address {
                        channel: address.channel.clone(),
                        place,
                    },
                    who: String::from("dotori"),
                    text,
                    before_card,
                })]
            }
            _ => Vec::new(),
        },
        Err(error) => {
            ts.conversation.push(Entry::DeliveryFailed {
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
    state
        .topic_mut(&None)
        .conversation
        .push(Entry::ChannelEnded {
            channel,
            detail: result.err().map(|error| error.detail),
        });
    Vec::new()
}
