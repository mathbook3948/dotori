//! The cards side of the channel: posting a card with buttons, settling it once answered, the
//! presses that come back, and where the owner reads them.

use dotori_core::BoxFuture;
use dotori_core::channel::ChannelError;
use dotori_core::message::Place;
use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::channel::card::Card;
use crate::channel::card::Cards;
use crate::channel::card::Posted;
use crate::channel::card::Press;
use crate::channel::link::Link;
use crate::channel::naming;

use super::OWNER_DIRECT;
use super::SlackChannel;
use super::envelope;

impl Cards for SlackChannel {
    fn post(&self, place: Place, card: Card) -> BoxFuture<'_, Result<Posted, ChannelError>> {
        Box::pin(async move {
            let (channel, thread) = self.destination(&place).await?;
            let channel = channel.as_str();
            let (room, message) = self
                .api
                .say_blocks(
                    channel,
                    thread,
                    &envelope::escaped(&card.title),
                    envelope::blocks(Some(&card), None),
                )
                .await
                .map_err(|error| ChannelError {
                    detail: error.detail(),
                })?;
            Ok(Posted { room, message })
        })
    }

    fn settle(
        &self,
        posted: Posted,
        card: Option<Card>,
        said: String,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            let words = match &card {
                Some(card) if said.is_empty() => &card.title,
                _ => &said,
            };
            self.api
                .update(
                    &posted.room,
                    &posted.message,
                    &envelope::escaped(words),
                    envelope::blocks(card.as_ref(), Some(&said)),
                )
                .await
                .map_err(|error| ChannelError {
                    detail: error.detail(),
                })
        })
    }

    fn presses(&self) -> mpsc::UnboundedReceiver<Press> {
        let (presses, heard) = mpsc::unbounded_channel();
        *self.presses.lock().expect("unpoisoned") = Some(presses);
        heard
    }

    fn direct_place(&self) -> Option<Place> {
        Some(Place::new(OWNER_DIRECT))
    }

    fn room(&self, place: Place) -> BoxFuture<'_, Option<naming::RoomName>> {
        Box::pin(async move { self.room_of(place.as_str()).await })
    }

    fn link(&self) -> watch::Receiver<Link> {
        self.link.subscribe()
    }
}
