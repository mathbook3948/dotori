//! What the owner's PCs tell each other about the phones, so that a sleeping phone is pushed
//! each notification once: where each phone wants them pushed, which phones hear them through
//! another PC's line, and whether the owner sees the conversation on another PC.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::OnceLock;
use std::sync::PoisonError;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Seated;
use dotori_connectors::peer::hub::Heard;
use dotori_link::notice::Seat;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;

use crate::main_session::Linked;
use crate::pc_store::KeptSeat;
use crate::pc_store::PcStore;

const SEATS: &str = "push_seats";
const PHONES: &str = "phones";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Present {
    #[serde(default)]
    watched: bool,
    #[serde(default)]
    staying: HashSet<String>,
}

/// The phones' push seats and who hears notifications where, on all of the owner's PCs.
pub(crate) struct Seats {
    app: Arc<AppChannel>,
    store: PcStore,
    linked: OnceLock<Linked>,
    elsewhere: Mutex<HashMap<String, Present>>,
}

impl Seats {
    pub(crate) fn new(app: Arc<AppChannel>, store: PcStore) -> Arc<Self> {
        Arc::new(Self {
            app,
            store,
            linked: OnceLock::new(),
            elsewhere: Mutex::default(),
        })
    }

    /// Shares the seats with the other PCs from now on.
    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    /// The phones to push a notification to from this PC now: those with a seat that hear it
    /// through no PC's line. None while another PC runs the main session, which pushes for all
    /// of them, or while the owner sees the conversation on another PC.
    pub(crate) fn asleep(&self) -> Result<Vec<(String, Seat)>, String> {
        let mut staying = self.app.staying().borrow().clone();
        if let Some(linked) = self.linked.get() {
            if !linked.runs_main() {
                return Ok(Vec::new());
            }
            for (pc, present) in self.elsewhere().iter() {
                if linked.hub.line_of(pc).is_none() {
                    continue;
                }
                if present.watched {
                    return Ok(Vec::new());
                }
                staying.extend(present.staying.iter().cloned());
            }
        }
        let book = dotori_connectors::peer::hub::Keep::book(&self.store)?;
        let mut seats = self.store.seats()?;
        seats.retain(|(phone, _)| book.find(phone).is_some() && !staying.contains(phone));
        Ok(seats)
    }

    /// Keeps `push` as where the phone `phone` wants its notifications pushed, on every PC.
    pub(crate) fn keep(&self, phone: &str, push: Option<&Seat>) -> Result<(), String> {
        if let Some(kept) = self.store.keep_seat(phone, push)?
            && let Some(linked) = self.linked.get()
        {
            linked.hub.broadcast(&seats_message(&[kept]));
        }
        Ok(())
    }

    /// Takes a message about the phones from another PC. Says whether it was one.
    pub(crate) fn hear(&self, heard: &Heard) -> bool {
        match heard.message.get("kind").and_then(Value::as_str) {
            Some("linked") => {
                self.tell(&heard.public_key);
                false
            }
            Some(SEATS) => {
                let seats = heard
                    .message
                    .get("seats")
                    .and_then(|seats| serde_json::from_value::<Vec<KeptSeat>>(seats.clone()).ok());
                if let Some(Err(error)) = seats.map(|seats| self.store.take_seats(&seats)) {
                    eprintln!(
                        "dotori: where the phones on {} take notifications was not kept: {error}",
                        heard.device
                    );
                }
                true
            }
            Some(PHONES) => {
                let present = heard
                    .message
                    .get("now")
                    .and_then(|now| serde_json::from_value(now.clone()).ok())
                    .unwrap_or_default();
                self.elsewhere().insert(heard.public_key.clone(), present);
                true
            }
            _ => false,
        }
    }

    fn tell(&self, pc: &str) {
        let Some(linked) = self.linked.get() else {
            return;
        };
        match self.store.kept_seats() {
            Ok(seats) if seats.is_empty() => {}
            Ok(seats) => {
                linked.hub.send(pc, seats_message(&seats));
            }
            Err(error) => eprintln!("dotori: the phones' seats were not sent: {error}"),
        }
        linked.hub.send(pc, present_message(&self.present()));
    }

    fn present(&self) -> Present {
        Present {
            watched: *self.app.watched().borrow(),
            staying: self.app.staying().borrow().clone(),
        }
    }

    fn elsewhere(&self) -> MutexGuard<'_, HashMap<String, Present>> {
        self.elsewhere
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn seats_message(seats: &[KeptSeat]) -> Value {
    json!({ "kind": SEATS, "seats": seats })
}

fn present_message(present: &Present) -> Value {
    json!({ "kind": PHONES, "now": present })
}

/// Keeps where each phone says to push its notifications, until the channel ends.
pub(crate) async fn keep(mut said: mpsc::UnboundedReceiver<Seated>, seats: Arc<Seats>) {
    while let Some(Seated { phone, push }) = said.recv().await {
        if let Err(error) = seats.keep(&phone, push.as_ref()) {
            eprintln!("dotori: a phone's notifications stay where they were: {error}");
        }
    }
}

/// Tells the other PCs whenever the phones that stay connected here change, or whether the owner
/// sees the conversation here does, until the channel ends.
pub(crate) async fn share(seats: Arc<Seats>, linked: Linked) {
    let mut watched = seats.app.watched();
    let mut staying = seats.app.staying();
    let mut told = Present::default();
    loop {
        let changed = tokio::select! {
            changed = watched.changed() => changed,
            changed = staying.changed() => changed,
        };
        if changed.is_err() {
            return;
        }
        let now = seats.present();
        if now != told {
            linked.hub.broadcast(&present_message(&now));
            told = now;
        }
    }
}

#[cfg(test)]
#[path = "seats.test.rs"]
mod tests;
