//! Notifications on the owner's phones. A phone that stays connected in the background hears
//! each one as a line and shows it itself. A phone that sleeps is woken through Expo's push
//! service with the words sealed by the key it gave this PC, so the services in between relay a
//! notification they cannot read.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Seated;
use dotori_connectors::peer::hub::Keep;
use dotori_link::notice;
use dotori_link::notice::Preview;
use dotori_link::notice::Pusher;
use dotori_link::notice::Seat;
use dotori_link::window::ToWindow;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;

use super::Platform;
use crate::pc_store::PcStore;
use crate::window::identity;
use crate::words::words;

/// Where Expo takes push messages for the phones it knows.
pub(crate) const EXPO: &str = "https://exp.host/--/api/v2/push/send";

/// The owner's phones as a place to notify.
pub(crate) struct Phones {
    app: Arc<AppChannel>,
    store: PcStore,
    endpoint: String,
    client: reqwest::Client,
    logged: Arc<AtomicBool>,
}

impl Phones {
    pub(crate) fn new(app: Arc<AppChannel>, store: PcStore, endpoint: &str) -> Self {
        Self {
            app,
            store,
            endpoint: endpoint.to_owned(),
            client: dotori_http::client().build().unwrap_or_default(),
            logged: Arc::new(AtomicBool::new(false)),
        }
    }

    fn asleep(&self) -> Vec<(String, Seat)> {
        let seats = match self.store.seats() {
            Ok(seats) => seats,
            Err(error) => {
                failed(&self.logged, &error);
                return Vec::new();
            }
        };
        let Ok(book) = self.store.book() else {
            return Vec::new();
        };
        let staying = self.app.staying();
        seats
            .into_iter()
            .filter(|(phone, _)| book.find(phone).is_some() && !staying.contains(phone))
            .collect()
    }
}

impl Platform for Phones {
    fn show(&self, tag: &str, title: &str, body: &str) {
        let preview = Preview {
            tag: tag.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
        };
        self.app.tell_phones(&ToWindow::Notice {
            preview: preview.clone(),
        });
        let (phones, messages): (Vec<String>, Vec<Value>) = self
            .asleep()
            .into_iter()
            .filter_map(|(phone, seat)| Some((phone, message(&seat, &preview)?)))
            .unzip();
        if messages.is_empty() {
            return;
        }
        let Ok(running) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let pushing = self
            .client
            .post(&self.endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, "application/json")
            .body(Value::Array(messages).to_string());
        let store = self.store.clone();
        let logged = Arc::clone(&self.logged);
        running.spawn(async move {
            let answer = match pushing.send().await {
                Ok(answer) => answer.text().await.unwrap_or_default(),
                Err(error) => {
                    failed(&logged, &error.to_string());
                    return;
                }
            };
            for phone in gone(&phones, &answer) {
                if let Err(error) = store.keep_seat(&phone, None) {
                    failed(&logged, &error);
                }
            }
        });
    }

    fn withdraw(&self, tag: &str) {
        self.app.tell_phones(&ToWindow::NoticeGone {
            tag: tag.to_owned(),
        });
    }

    fn withdraw_all(&self) {
        self.app.tell_phones(&ToWindow::NoticesGone);
    }
}

/// The push message that brings `preview` to the phone at `seat`. Apple's shows the assistant's
/// name and a word that something came until the phone opens the sealed words. Google's carries
/// only the sealed words, for the app to open and show.
pub(crate) fn message(seat: &Seat, preview: &Preview) -> Option<Value> {
    let sealed = notice::seal(&seat.seal, preview)?;
    Some(match seat.pusher {
        Pusher::Apple => json!({
            "to": seat.address.expose(),
            "title": identity::name(),
            "body": words().chat.sealed_notice,
            "mutableContent": true,
            "sound": "default",
            "data": { "sealed": sealed },
        }),
        Pusher::Google => json!({
            "to": seat.address.expose(),
            "priority": "high",
            "data": { "sealed": sealed },
        }),
    })
}

fn gone(phones: &[String], answer: &str) -> Vec<String> {
    let Ok(answer) = serde_json::from_str::<Value>(answer) else {
        return Vec::new();
    };
    let Some(tickets) = answer.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    phones
        .iter()
        .zip(tickets)
        .filter(|(_, ticket)| {
            ticket.pointer("/details/error").and_then(Value::as_str) == Some("DeviceNotRegistered")
        })
        .map(|(phone, _)| phone.clone())
        .collect()
}

/// Keeps where each phone says to push its notifications, until the channel ends.
pub(crate) async fn keep_seats(mut seats: mpsc::UnboundedReceiver<Seated>, store: PcStore) {
    while let Some(Seated { phone, push }) = seats.recv().await {
        if let Err(error) = store.keep_seat(&phone, push.as_ref()) {
            eprintln!("dotori: a phone's notifications stay where they were: {error}");
        }
    }
}

fn failed(logged: &AtomicBool, error: &str) {
    if !logged.swap(true, Ordering::Relaxed) {
        eprintln!("dotori: phone notifications failed: {error}");
    }
}

#[cfg(test)]
#[path = "phones.test.rs"]
mod tests;
