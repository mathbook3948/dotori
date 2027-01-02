use std::error::Error;
use std::fmt;
use std::sync::Arc;

use crate::BoxFuture;
use crate::id::ChannelId;
use crate::llm::Failure;
use crate::message::Address;
use crate::message::Content;
use crate::message::Incoming;
use crate::message::Place;
use crate::tool::Origin;

/// One connection, such as Slack. It holds no conversation state.
/// It decides only whether a message is the owner's and addressed to the assistant.
pub trait Channel: Send + Sync + 'static {
    fn id(&self) -> &ChannelId;

    /// Receives until the connection closes and pushes only the owner's messages to the assistant.
    /// Core drops this future on shutdown.
    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>>;

    /// Core calls this one delivery at a time per channel, so replies keep their order. The
    /// files go after the text. When some are not sent, the error names them and says why.
    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>>;

    /// Delivers words the assistant says ahead of a card that asks the owner for something, as
    /// [`Channel::deliver`] does. The card shows only once this is done.
    fn deliver_before_card(
        &self,
        place: Place,
        content: Content,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.deliver(place, content)
    }

    /// Where a delivery goes so that only the owner reads it, such as a direct message.
    fn private_place(&self) -> Place;
}

/// The app chat window. Besides its own conversation it shows the traffic of every other channel.
pub trait AppWindow: Channel {
    fn show(&self, traffic: Traffic) -> BoxFuture<'_, Result<(), ChannelError>>;

    /// Whether the assistant is at work now in `topic`, thinking or running tools. Core calls this
    /// each time that changes, and with false when it stops.
    fn working(&self, _topic: Option<&str>, _busy: bool) {}

    /// Core calls this when the model could not answer and nothing more is under way. `origin`
    /// is where the owner asked for it, if a card should go there too.
    fn failed(
        &self,
        _topic: Option<&str>,
        _failure: Failure,
        _detail: String,
        _origin: Option<Origin>,
    ) {
    }

    /// Core calls this when the owner's ask to try again was taken and the model is called again.
    fn retried(&self, _topic: Option<&str>) {}

    /// The name of the PC the main session runs on now, stamped on every message as it arrives.
    fn host(&self) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug)]
pub struct Traffic {
    pub topic: Option<String>,
    pub address: Address,
    pub who: String,
    pub text: String,
    /// Where the files that went with the text are, by path.
    pub files: Vec<String>,
    /// Whether the assistant said this ahead of a card that asks the owner for something.
    pub before_card: bool,
}

/// Where a channel pushes its messages. Core binds each inbox to one channel,
/// so a channel cannot speak as another.
pub trait Inbox: Send + Sync {
    /// Waits while the queue is full, which throttles a flooding channel.
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>>;

    /// Asks the assistant to look for something to bring up, which `incoming` tells it in dotori's
    /// own words. Nothing of it is kept or shown unless the assistant says or does something. Says
    /// whether it looked: it does not while anything else is under way, and gives the look up when
    /// the owner speaks first.
    fn check_in(&self, incoming: Incoming) -> BoxFuture<'_, Result<bool, InboxClosedError>> {
        let _ = incoming;
        Box::pin(async { Err(InboxClosedError) })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxClosedError;

impl fmt::Display for InboxClosedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "agent inbox is closed")
    }
}

impl Error for InboxClosedError {}

#[derive(Clone, Debug)]
pub struct ChannelError {
    pub detail: String,
}

impl fmt::Display for ChannelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "channel failed: {}", self.detail)
    }
}

impl Error for ChannelError {}
