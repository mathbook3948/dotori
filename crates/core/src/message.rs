use std::error::Error;
use std::fmt;
use std::time::SystemTime;

use crate::id::ChannelId;
use crate::id::ExternalMessageId;
use crate::id::ExternalUserId;

/// Where inside a channel a message came from and a reply goes, such as a Slack thread.
/// The connector mints it. Core stores it and hands it back unread.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place(String);

impl Place {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Address {
    pub channel: ChannelId,
    pub place: Place,
}

impl Address {
    /// Whether what comes from here is another topic's answer to a job passed on to it.
    pub fn is_answer(&self) -> bool {
        self.channel.as_str() == TOPIC && self.place.as_str().starts_with(ANSWERED)
    }
}

/// What was said: text, files, or both, never neither. A file that was sent but could not be
/// fetched counts as said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    text: String,
    attachments: Vec<Attachment>,
    missed: Vec<Missed>,
    quote: Option<Quote>,
    owner_said: Vec<OwnerSaid>,
}

impl Content {
    pub fn parse(text: impl Into<String>) -> Result<Self, EmptyContentError> {
        Self::with_attachments(text, Vec::new())
    }

    /// Blank text is kept when files came with it, since the files are what was said.
    pub fn with_attachments(
        text: impl Into<String>,
        attachments: Vec<Attachment>,
    ) -> Result<Self, EmptyContentError> {
        Self::received(text, attachments, Vec::new())
    }

    /// What arrived from a channel: the text, the files fetched, and the ones that were not.
    pub fn received(
        text: impl Into<String>,
        attachments: Vec<Attachment>,
        missed: Vec<Missed>,
    ) -> Result<Self, EmptyContentError> {
        let text = text.into();
        if text.trim().is_empty() && attachments.is_empty() && missed.is_empty() {
            return Err(EmptyContentError);
        }
        Ok(Self {
            text,
            attachments,
            missed,
            quote: None,
            owner_said: Vec::new(),
        })
    }

    /// The same words, answering the earlier message `quote` names.
    pub fn quoting(self, quote: Option<Quote>) -> Self {
        Self { quote, ..self }
    }

    /// The same words, passed on because of what the owner said in `owner_said`, oldest first.
    pub fn passing_on(self, owner_said: Vec<OwnerSaid>) -> Self {
        Self { owner_said, ..self }
    }

    /// What the owner said that led dotori to pass these words on, oldest first.
    pub fn owner_said(&self) -> &[OwnerSaid] {
        &self.owner_said
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn attachments(&self) -> &[Attachment] {
        &self.attachments
    }

    /// The files, to say more exactly where each one is.
    pub fn attachments_mut(&mut self) -> &mut [Attachment] {
        &mut self.attachments
    }

    pub fn missed(&self) -> &[Missed] {
        &self.missed
    }

    /// The earlier message these words answer, when the owner picked one.
    pub fn quote(&self) -> Option<&Quote> {
        self.quote.as_ref()
    }

    /// The paths of its files that windows show when it went over `channel`: only what passes
    /// between topics, and what dotori brings up by itself, has files here for the owner to open.
    pub fn traffic_files(&self, channel: &ChannelId) -> Vec<String> {
        match channel.as_str() {
            TOPIC | CHECK_IN => self.paths(),
            _ => Vec::new(),
        }
    }

    /// Where its files are, by path.
    pub fn paths(&self) -> Vec<String> {
        self.attachments
            .iter()
            .map(|attachment| attachment.path.clone())
            .collect()
    }

    /// The text alone and the files alone, each when there is any, so each is delivered and
    /// fails on its own.
    pub fn split(self) -> (Option<Content>, Option<Content>) {
        let files = (!self.attachments.is_empty()).then(|| Content {
            text: String::new(),
            attachments: self.attachments,
            missed: Vec::new(),
            quote: None,
            owner_said: Vec::new(),
        });
        let text = (!self.text.trim().is_empty()).then(|| Content {
            text: self.text,
            attachments: Vec::new(),
            missed: Vec::new(),
            quote: self.quote,
            owner_said: self.owner_said,
        });
        (text, files)
    }
}

/// An earlier message that new words answer: who said it, when, where, and its words. It is kept
/// whole, since the conversation that answers it may not hold it, but for one longer than
/// [`Quote::KEPT`] characters, which ends in an ellipsis there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    by: Speaker,
    text: String,
    at: Option<SystemTime>,
    said_in: Option<Address>,
}

/// Who said a quoted message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    Owner,
    Assistant,
}

impl Quote {
    /// How many characters of the quoted words are kept.
    pub const KEPT: usize = 20_000;

    pub fn new(by: Speaker, text: &str, at: Option<SystemTime>) -> Self {
        let text = text.trim();
        let text = match text.char_indices().nth(Self::KEPT) {
            Some((end, _)) => format!("{}…", text[..end].trim_end()),
            None => text.to_owned(),
        };
        Self {
            by,
            text,
            at,
            said_in: None,
        }
    }

    /// The same quote of a message said at `address`, somewhere else than the conversation that
    /// answers it.
    #[must_use]
    pub fn said_in(self, address: Option<Address>) -> Self {
        Self {
            said_in: address,
            ..self
        }
    }

    pub fn by(&self) -> Speaker {
        self.by
    }

    /// Where the message was said, or `None` for one of the conversation that answers it.
    pub fn address(&self) -> Option<&Address> {
        self.said_in.as_ref()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn at(&self) -> Option<SystemTime> {
        self.at
    }
}

/// A file sent with a message that this PC could not fetch, such as one larger than the
/// channel lets a bot download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    /// The file's name as the sender's app showed it.
    pub name: String,
    pub size: Option<u64>,
    /// Why it was not fetched, in a sentence the model can pass on.
    pub reason: String,
}

/// A file the owner sent, named by where it was, not copied. `size` and `modified_ms` are what
/// the file was when sent, so a reader can tell it changed or went away since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    /// Absolute, on the PC the owner sent it from.
    pub path: String,
    pub size: u64,
    pub modified_ms: u64,
    /// Set when the file is a picture a model can look at.
    pub image: Option<ImageFormat>,
    /// The PC the file is on, when that is not the PC that heard the message.
    pub pc: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageFormat {
    /// The format a file starts with, from its first bytes.
    pub fn sniff(head: &[u8]) -> Option<Self> {
        if head.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }

    pub fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyContentError;

impl fmt::Display for EmptyContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "message content is empty")
    }
}

impl Error for EmptyContentError {}

/// What a connector hands to its inbox: only the owner's messages addressed to the assistant.
/// Others' messages never arrive. Core trusts everything it receives.
/// It carries no channel id. The inbox stamps the channel.
#[derive(Clone, Debug)]
pub struct Incoming {
    pub id: ExternalMessageId,
    pub place: Place,
    pub sender_id: ExternalUserId,
    pub sender_name: String,
    pub content: Content,
    pub audience: Audience,
    /// When the owner said it, if that was earlier than it arrived. The inbox stamps arrival
    /// when this is `None`.
    pub at: Option<SystemTime>,
    /// The name of the PC the owner typed it on, for a channel that runs on the owner's PCs, or
    /// `None` when they typed it on their phone.
    pub pc: Option<String>,
    /// The topic this message belongs to, or `None` for the default conversation.
    pub topic: Option<String>,
}

/// Who can read the room a message came from, as its channel saw it when the message arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audience {
    /// Only the owner and dotori, such as the app window or a direct message.
    Owner,
    /// The owner and other people. `some` names a few of the others and `total` counts everyone
    /// but dotori, the owner included.
    People { some: Vec<String>, total: usize },
    /// Anyone in a wider group can read it, such as everyone in a Slack workspace.
    Anyone(String),
}

impl Audience {
    /// Who can read the room, as the model is told.
    pub fn readers(&self) -> String {
        match self {
            Self::Owner => String::from("only the owner"),
            Self::People { some, total } => {
                let others = total.saturating_sub(1);
                let person = if others == 1 { "person" } else { "people" };
                if some.is_empty() {
                    format!("the owner and {others} other {person}")
                } else {
                    format!(
                        "the owner and {others} other {person}, such as {}",
                        some.join(", ")
                    )
                }
            }
            Self::Anyone(scope) => format!("anyone in {scope}"),
        }
    }
}

/// The internal channel that carries messages and replies between conversation topics.
pub const TOPIC: &str = "topic";
/// What the place of another topic's answer on [`TOPIC`] starts with.
pub const ANSWERED: &str = "reply:";
/// The internal channel a routine's task comes in on when it runs.
pub const ROUTINE: &str = "routine";
/// The internal channel dotori's own look for something to bring up comes in on.
pub const CHECK_IN: &str = "check-in";

/// Whose words a message holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Owner,
    /// dotori itself, passing words on from another of its conversations.
    Dotori,
    /// A routine the owner set up, on its own schedule.
    Routine,
    /// dotori's own timer, which has it look for something to bring up.
    CheckIn,
    /// Someone else, only in records from before dotori heard the owner alone.
    Other,
}

impl Role {
    /// Whose words come in on `channel`. The connectors hand over only the owner's messages, so
    /// all but dotori's own channels carry the owner's words.
    pub fn on(channel: &ChannelId) -> Self {
        match channel.as_str() {
            TOPIC => Self::Dotori,
            ROUTINE => Self::Routine,
            CHECK_IN => Self::CheckIn,
            _ => Self::Owner,
        }
    }

    /// The role as the model is told.
    pub fn name(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Dotori => "you",
            Self::Routine => "routine",
            Self::CheckIn => "check-in",
            Self::Other => "other",
        }
    }
}

/// A message of the owner's that led dotori to pass words on to another conversation, kept
/// beside those words as the owner said it. `channel` and `message` name the original, so
/// forgetting it finds this copy too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerSaid {
    pub channel: ChannelId,
    pub message: ExternalMessageId,
    pub text: String,
    pub at: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub id: ExternalUserId,
    pub name: String,
    pub role: Role,
}

/// An inbound message after core stamped its channel and resolved its sender.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: ExternalMessageId,
    pub address: Address,
    pub sender: Sender,
    pub content: Content,
    /// `None` only in records from before rooms were described.
    pub audience: Option<Audience>,
    /// When dotori received it, or `None` where nothing kept the time.
    pub at: Option<SystemTime>,
    /// The name of the PC the owner typed it on, for a channel that runs on the owner's PCs, or
    /// `None` when they typed it on their phone.
    pub pc: Option<String>,
    /// The name of the PC the main session ran on when it arrived.
    pub host: Option<String>,
}

#[cfg(test)]
#[path = "message.test.rs"]
mod tests;
