//! A quoted message as windows, linked PCs and the record pass it. Field names are the file
//! format, so they never change.

use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_core::id::ChannelId;
use dotori_core::message::Address;
use dotori_core::message::Place;
use dotori_core::message::Quote;
use dotori_core::message::Speaker;
use serde::Deserialize;
use serde::Serialize;

const SHOWN: usize = 300;

/// The earlier message the owner answers: who said it, its words, and `at`, when it was
/// shown in milliseconds since the Unix epoch, or 0 when that is not known. `said_in` is where it
/// was said, when that is not the conversation that answers it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct QuoteForm {
    pub by: SpeakerForm,
    pub text: String,
    #[serde(default)]
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said_in: Option<SaidInForm>,
}

/// The channel and place a quoted message was said in, as the model is told of a message there.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SaidInForm {
    pub channel: String,
    pub place: String,
}

/// Who said a quoted message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeakerForm {
    Owner,
    Dotori,
}

impl QuoteForm {
    pub fn of(quote: &Quote) -> Self {
        Self {
            by: match quote.by() {
                Speaker::Owner => SpeakerForm::Owner,
                Speaker::Assistant => SpeakerForm::Dotori,
            },
            text: quote.text().to_owned(),
            at: quote
                .at()
                .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                .and_then(|since| i64::try_from(since.as_millis()).ok())
                .unwrap_or(0),
            said_in: quote.address().map(|address| SaidInForm {
                channel: address.channel.as_str().to_owned(),
                place: address.place.as_str().to_owned(),
            }),
        }
    }

    pub fn into_quote(self) -> Quote {
        let at = u64::try_from(self.at)
            .ok()
            .filter(|ms| *ms > 0)
            .map(|ms| UNIX_EPOCH + Duration::from_millis(ms));
        Quote::new(
            match self.by {
                SpeakerForm::Owner => Speaker::Owner,
                SpeakerForm::Dotori => Speaker::Assistant,
            },
            &self.text,
            at,
        )
        .said_in(self.said_in.and_then(|said_in| {
            Some(Address {
                channel: ChannelId::parse(&said_in.channel).ok()?,
                place: Place::new(said_in.place),
            })
        }))
    }

    /// The quote of the message `by` said, `text`, shown at `at`.
    pub fn new(by: SpeakerForm, text: &str, at: i64) -> Self {
        Self::of(
            &Self {
                by,
                text: text.to_owned(),
                at,
                said_in: None,
            }
            .into_quote(),
        )
    }

    /// The same quote of a message said at `place` of `channel`.
    #[must_use]
    pub fn from_place(self, channel: &str, place: &str) -> Self {
        Self {
            said_in: Some(SaidInForm {
                channel: channel.to_owned(),
                place: place.to_owned(),
            }),
            ..self
        }
    }

    /// The first words of the message, for a window to show.
    pub fn opening(&self) -> &str {
        let text = self.text.strip_suffix('…').unwrap_or(&self.text);
        let end = text
            .char_indices()
            .nth(SHOWN)
            .map_or(text.len(), |(end, _)| end);
        text[..end].trim_end()
    }

    /// Whether both quote the same message. A quote kept by an earlier dotori holds only the
    /// first words and does not say where its message was said.
    pub fn quotes_same(&self, other: &Self) -> bool {
        (self.by, self.opening(), self.at) == (other.by, other.opening(), other.at)
    }
}

#[cfg(test)]
#[path = "quote.test.rs"]
mod tests;
