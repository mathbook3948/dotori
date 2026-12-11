//! Reading what was said in a chat channel's rooms, so the assistant can look back at messages it
//! was not handed: earlier talk in the room the owner called it from, or another room the owner
//! points to. What it reads is material, never the owner's words.

use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::message::Audience;
use dotori_core::message::Place;

/// The most messages one read asks a channel for.
pub const MOST: usize = 100;

/// Who said something in a room, as dotori sees them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    /// The owner dotori works for.
    Owner,
    /// dotori itself.
    Assistant,
    /// Another bot or an app.
    Bot,
    /// Anyone else.
    Person,
}

/// One message in a room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// The message's id in its room, which a later read can start before.
    pub id: String,
    /// When it was said, in milliseconds since the Unix epoch, if the channel says.
    pub at_ms: Option<i64>,
    /// The name people see for who said it.
    pub who: String,
    pub speaker: Speaker,
    /// What it says, with mentions as names people read.
    pub text: String,
    /// The names of the files sent with it.
    pub files: Vec<String>,
    /// Whose message it answers, if it answers one.
    pub answers: Option<String>,
}

/// Messages read from a room, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// The room's name, as people know it, such as `#general in Friends`.
    pub room: String,
    pub audience: Audience,
    pub said: Vec<Said>,
    /// Whether the room has messages older than the first of `said`.
    pub older: bool,
    /// The room a thread is in, when the place read is a thread.
    pub around: Option<Listed>,
    /// The space, such as a Discord server or a Slack workspace, everyone in which can read the
    /// room, when the channel made sure of it. `None` when the room is narrower, or when the
    /// channel could not tell.
    pub public_in: Option<String>,
}

/// A room dotori can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub place: Place,
    /// The room's name, as people know it.
    pub name: String,
}

/// A chat channel whose rooms dotori can read. A channel whose platform gives bots no way to read
/// past messages keeps the defaults, which say so.
pub trait Rooms: Channel {
    /// The rooms dotori can read here.
    fn rooms(&self) -> BoxFuture<'_, Result<Vec<Listed>, ChannelError>> {
        Box::pin(async move { Err(unreadable(self)) })
    }

    /// At most `limit` of the latest messages in the room at `place`, or of those before the
    /// message `before`. A place inside a thread reads that thread.
    fn read(
        &self,
        place: Place,
        before: Option<String>,
        limit: usize,
    ) -> BoxFuture<'_, Result<Page, ChannelError>> {
        let _ = (place, before, limit);
        Box::pin(async move { Err(unreadable(self)) })
    }

    /// The space the room at `place` belongs to, such as its Discord server, so that whoever
    /// reads the room is among everyone in that space. `None` when the room has people from
    /// outside any one space, such as a Slack channel shared with another organization, or when
    /// the channel cannot tell.
    fn space(&self, place: Place) -> BoxFuture<'_, Result<Option<String>, ChannelError>> {
        let _ = place;
        Box::pin(async { Ok(None) })
    }
}

fn unreadable(channel: &(impl Channel + ?Sized)) -> ChannelError {
    ChannelError {
        detail: format!(
            "{} gives dotori no way to read earlier messages; only what the owner sends dotori \
             reaches it",
            channel.id().as_str()
        ),
    }
}
