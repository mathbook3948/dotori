//! The cards side of the channel: posting a card with buttons, settling it once answered, the
//! presses that come back, and where the owner reads them.

use dotori_core::BoxFuture;
use dotori_core::channel::ChannelError;
use dotori_core::message::Place;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::channel::card::Card;
use crate::channel::card::Cards;
use crate::channel::card::Posted;
use crate::channel::card::Press;
use crate::channel::link::Link;
use crate::channel::naming::RoomName;

use super::DiscordChannel;
use super::Failed;
use super::OWNER_DIRECT;
use super::failed;
use super::messages::card_message;
use super::messages::target;

pub(super) fn refused(failed: Failed) -> ChannelError {
    match failed {
        Failed::Refused(detail) => ChannelError {
            detail: format!(
                "{detail}; the bot needs View Channels and Read Message History in that room, \
                 or the room is gone"
            ),
        },
        failed => self::failed(failed),
    }
}

impl Cards for DiscordChannel {
    fn post(&self, place: Place, card: Card) -> BoxFuture<'_, Result<Posted, ChannelError>> {
        Box::pin(async move {
            let (channel, answering) = target(place.as_str()).ok_or_else(|| ChannelError {
                detail: format!("{} is not a Discord channel", place.as_str()),
            })?;
            let channel = match channel {
                Some(channel) => channel,
                None => self.direct_channel().await.map_err(failed)?,
            };
            let mut body = card_message(Some(&card), None);
            body["flags"] = json!(1 << 2);
            if let Some(message) = &answering {
                body["message_reference"] =
                    json!({ "message_id": message, "fail_if_not_exists": false });
            }
            let sent = self.send(&channel, body).await.map_err(failed)?;
            let message = sent
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| ChannelError {
                    detail: String::from("Discord gave the card no message id"),
                })?
                .to_owned();
            Ok(Posted {
                room: channel,
                message,
            })
        })
    }

    fn settle(
        &self,
        posted: Posted,
        card: Option<Card>,
        said: String,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            let path = format!("/channels/{}/messages/{}", posted.room, posted.message);
            self.patiently(
                Method::PATCH,
                &path,
                card_message(card.as_ref(), Some(&said)),
            )
            .await
            .map(drop)
            .map_err(failed)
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

    fn room(&self, place: Place) -> BoxFuture<'_, Option<RoomName>> {
        Box::pin(async move { self.room_of(place.as_str()).await })
    }

    fn link(&self) -> watch::Receiver<Link> {
        self.link.subscribe()
    }
}
