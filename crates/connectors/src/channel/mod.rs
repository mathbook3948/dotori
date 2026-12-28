pub mod app;
pub mod card;
pub mod discord;
pub mod files;
pub mod link;
mod mention;
pub mod naming;
pub mod room;
pub mod slack;
pub mod telegram;
mod written;

/// The channel the results of the calls the owner allowed or declined come in on. They are data
/// from a tool, not the owner's words.
pub const DECISION: &str = "decision";

/// The internal channel that carries messages and replies between conversation topics.
pub const TOPIC: &str = "topic";
/// What the place of a request that the default conversation passed on to a topic starts with.
pub const PASSED_FROM_DEFAULT: &str = "req:default:";
