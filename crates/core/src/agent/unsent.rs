use crate::agent::cut::HELD_AT_STOP;
use crate::agent::cut::MOVED;
use crate::message::Address;
use crate::message::TOPIC;

pub(super) const FAILED: &str = "held back until the calls beside it were done, and one failed, so \
    it may not be true";
pub(super) const REPEATED: &str = "not sent again, because these very words already went out";
pub(super) const ASKED: &str = "held back until the calls beside it were done, and one waits for \
    the owner's answer on a card, so it may not be true yet";
pub(super) const HELD_FOR_THE_OWNER: &str = "held back until the calls beside it were done, and \
    the owner wrote first";
/// Why a retelling did not go out. The model is called once more to say only what is new.
pub(super) const RETOLD: &str = "not sent, because the owner has already read most of it in the \
    channel's answer here. Say only what that answer does not, or call end_turn when there is \
    nothing to add";

/// Whether the app still shows words that did not reach the chat room `address`, for the reason
/// `detail`, so the owner reads an answer the room never got. What dotori kept back itself was
/// not meant to be read, and what another PC says again is shown when it is said there.
pub fn shown_though_unsent(address: &Address, detail: &str) -> bool {
    address.channel.as_str() != TOPIC
        && ![
            FAILED,
            REPEATED,
            ASKED,
            RETOLD,
            HELD_FOR_THE_OWNER,
            HELD_AT_STOP,
            MOVED,
        ]
        .contains(&detail)
}
