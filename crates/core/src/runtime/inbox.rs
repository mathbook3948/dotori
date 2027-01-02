use std::sync::Arc;
use std::time::SystemTime;

use tokio::sync::mpsc;

use crate::BoxFuture;
use crate::agent::Event;
use crate::channel::AppWindow;
use crate::channel::Inbox;
use crate::channel::InboxClosedError;
use crate::id::ChannelId;
use crate::message::Incoming;
use crate::runtime::handle::ask;
use crate::runtime::shell::Acks;
use crate::runtime::shell::Waiting;

/// The inbox handed to one channel. It stamps that channel's id on every message, and the PC
/// the main session runs on as the app window names it.
pub(crate) struct ChannelInbox {
    channel: ChannelId,
    app: Arc<dyn AppWindow>,
    tx: mpsc::Sender<Event>,
    acks: Acks,
}

impl ChannelInbox {
    pub(crate) fn new(
        channel: ChannelId,
        app: Arc<dyn AppWindow>,
        tx: mpsc::Sender<Event>,
        acks: Acks,
    ) -> Self {
        Self {
            channel,
            app,
            tx,
            acks,
        }
    }
}

impl Inbox for ChannelInbox {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        Box::pin(async move {
            let at = incoming.at.unwrap_or_else(SystemTime::now);
            self.tx
                .send(Event::Received {
                    channel: self.channel.clone(),
                    incoming,
                    at,
                    host: self.app.host(),
                })
                .await
                .map_err(|_| InboxClosedError)
        })
    }

    fn check_in(&self, incoming: Incoming) -> BoxFuture<'_, Result<bool, InboxClosedError>> {
        Box::pin(async move {
            let at = incoming.at.unwrap_or_else(SystemTime::now);
            ask(&self.tx, &self.acks, Waiting::Taken, |ack| Event::CheckIn {
                channel: self.channel.clone(),
                incoming,
                at,
                host: self.app.host(),
                ack,
            })
            .await
            .ok_or(InboxClosedError)
        })
    }
}
