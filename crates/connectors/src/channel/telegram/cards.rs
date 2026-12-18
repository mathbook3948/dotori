//! The cards side of the channel: posting a card with buttons, settling it once answered, the
//! presses that come back, and where the owner reads them.

use dotori_core::BoxFuture;
use dotori_core::channel::ChannelError;
use dotori_core::message::Place;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::channel::card;
use crate::channel::card::Card;
use crate::channel::card::Cards;
use crate::channel::card::Posted;
use crate::channel::card::Press;
use crate::channel::link::Link;
use crate::channel::naming::RoomName;

use super::OWNER_DIRECT;
use super::PIECE;
use super::TIMEOUT;
use super::TelegramChannel;
use super::failed;
use super::messages::keyboard;
use super::messages::target;

impl Cards for TelegramChannel {
    fn post(&self, place: Place, card: Card) -> BoxFuture<'_, Result<Posted, ChannelError>> {
        Box::pin(async move {
            let (chat, answering) =
                target(place.as_str(), self.owner).ok_or_else(|| ChannelError {
                    detail: format!("{} is not a Telegram chat", place.as_str()),
                })?;
            let mut body = json!({
                "chat_id": chat,
                "text": card.text(None, PIECE),
                "link_preview_options": { "is_disabled": true },
            });
            if !card.buttons.is_empty() {
                body["reply_markup"] = keyboard(&card);
            }
            if let Some(message) = answering {
                body["reply_parameters"] =
                    json!({ "message_id": message, "allow_sending_without_reply": true });
            }
            let sent = self
                .call("sendMessage", body, TIMEOUT)
                .await
                .map_err(failed)?;
            let message = sent
                .get("message_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| ChannelError {
                    detail: String::from("Telegram gave the card no message id"),
                })?;
            Ok(Posted {
                room: chat.to_string(),
                message: message.to_string(),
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
            let text = match &card {
                Some(card) => card.text(Some(&said), PIECE),
                None => card::cut(&said, PIECE),
            };
            let body = json!({
                "chat_id": posted.room.parse::<i64>().map_err(|_| ChannelError {
                    detail: format!("{} is not a Telegram chat", posted.room),
                })?,
                "message_id": posted.message.parse::<i64>().map_err(|_| ChannelError {
                    detail: format!("{} is not a Telegram message", posted.message),
                })?,
                "text": text,
                "link_preview_options": { "is_disabled": true },
            });
            self.call("editMessageText", body, TIMEOUT)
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
