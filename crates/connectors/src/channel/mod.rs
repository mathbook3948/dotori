mod again;
pub mod app;
pub mod card;
pub mod discord;
mod ear;
pub mod earlier;
pub mod files;
pub mod link;
mod mention;
pub mod naming;
pub mod room;
pub mod slack;
pub mod telegram;
mod written;

use dotori_core::id::ExternalMessageId;
use dotori_core::tool::ToolCallId;

/// The channel the results of the calls the owner allowed or declined come in on. They are data
/// from a tool, not the owner's words.
pub const DECISION: &str = "decision";

/// What the place of a request that the default conversation passed on to a topic starts with.
pub const PASSED_FROM_DEFAULT: &str = "req:default:";
/// The card and the call a message on the decision channel tells about, from its id. A message
/// from a dotori that did not name the call gives only the card.
pub fn told_about(message: &ExternalMessageId) -> Option<(u64, Option<ToolCallId>)> {
    let told = message.as_str().strip_prefix(DECISION)?.strip_prefix('-')?;
    let (card, call) = match told.split_once('-') {
        Some((card, call)) => (card, Some(ToolCallId::new(call))),
        None => (told, None),
    };
    Some((card.parse().ok()?, call))
}

pub use dotori_core::message::ANSWERED;
pub use dotori_core::message::TOPIC;
