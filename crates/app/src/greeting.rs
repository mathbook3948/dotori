//! The first words of an assistant with no conversation yet. The main session gets one note it
//! answers with a greeting, and every window, a phone too, shows that greeting as an ordinary
//! reply and never shows the note.

use std::future;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Audience;
use dotori_core::message::CHECK_IN;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Place;
use dotori_core::record::RecordStore;
use dotori_link::window::ToWindow;

/// The channel the note comes in on, and the thread the greeting goes to.
pub(crate) const GREETING: &str = "greeting";

fn note(name: &str, language: &str) -> String {
    format!(
        "The owner just finished setting up and opened the chat window. They have not written \
         anything yet, and this note is in English only for you, so greet them in {language}, \
         in this thread, with two `say` calls. In the first, say \
         hello, give your name, {name}, as their personal assistant, and tell them to call on you \
         whenever they are curious about something or short of hands. In the second, ask what \
         you should call them. When they answer, keep what to call them with `edit_instructions`."
    )
}

/// Whether the owner is new: nothing said here, and this PC never joined another.
pub(crate) async fn is_new(records: &dyn RecordStore, joined: bool) -> bool {
    !joined && records.load().await.is_ok_and(|records| records.is_empty())
}

/// Hands the main session the note once, and takes nothing back, since the greeting reaches the
/// window as the channel's traffic.
pub(crate) struct Greeting {
    id: ChannelId,
    note: String,
    sent: AtomicBool,
}

impl Greeting {
    /// A greeting from the assistant called `name`, in the language `language` names in English.
    pub(crate) fn new(name: &str, language: &str) -> Self {
        Self {
            id: ChannelId::parse(GREETING).expect("a valid channel id"),
            note: note(name, language),
            sent: AtomicBool::new(false),
        }
    }
}

impl Channel for Greeting {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            if !self.sent.swap(true, Ordering::SeqCst) {
                let content = Content::parse(self.note.clone()).map_err(|error| ChannelError {
                    detail: error.to_string(),
                })?;
                let incoming = Incoming {
                    id: ExternalMessageId::new(String::from(GREETING)),
                    place: Place::new(GREETING),
                    sender_id: ExternalUserId::new(GREETING),
                    sender_name: String::from(GREETING),
                    content,
                    audience: Audience::Owner,
                    at: None,
                    pc: None,
                    topic: None,
                };
                if inbox.push(incoming).await.is_err() {
                    return Ok(());
                }
            }
            future::pending().await
        })
    }

    fn deliver(&self, _place: Place, _content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async { Ok(()) })
    }

    fn private_place(&self) -> Place {
        Place::new(GREETING)
    }
}

/// How windows are shown `event`: what dotori says to a note of its own, the greeting's or a
/// check-in's, as its reply, the note not at all, and everything else as it is. The daemon shapes
/// every window line with it.
pub(crate) fn shown(event: ToWindow) -> Option<ToWindow> {
    match event {
        ToWindow::Traffic {
            channel,
            who,
            text,
            at,
            files,
            before_card,
            ..
        } if channel == GREETING || channel == CHECK_IN => {
            (who == "dotori").then_some(ToWindow::Reply {
                text,
                files,
                at,
                before_card,
            })
        }
        event => Some(event),
    }
}

#[cfg(test)]
#[path = "greeting.test.rs"]
mod tests;
