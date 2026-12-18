//! Where a message was said, in the names the chat app shows, so a window never shows its ids.

use serde::Deserialize;
use serde::Serialize;

/// Where a message was said, as the chat app names it now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoomName {
    /// The owner's direct messages with dotori.
    Direct,
    /// A room other people may be in: `name` as the app writes it, such as `#general`, inside
    /// the server `group` where the owner may be in more than one, and in `thread` if the
    /// message was said in one.
    Shared {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<Thread>,
    },
}

/// A thread inside a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Thread {
    /// A thread the app gives no title, such as a Slack thread.
    Untitled,
    /// A thread with the title the app shows, such as a Discord thread.
    Titled { title: String },
}

#[cfg(test)]
#[path = "room.test.rs"]
mod tests;
