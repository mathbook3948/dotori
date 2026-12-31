//! The connections browsers hold, so many from one address and in all. A browser keeps a
//! connection it is done with for its next request, so when there is no room, one that waits for
//! nothing is asked to leave for the one that arrives. A page's files so never keep out the line
//! the page talks through.

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time;

use super::dialing::Doorway;
use super::dialing::Turn;

const ROOM_WAIT: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub(super) struct Guests {
    doorway: Doorway,
    from_one: usize,
    staying: Arc<Mutex<Vec<Arc<Stay>>>>,
    left: Arc<Notify>,
}

#[derive(Debug)]
struct Stay {
    from: IpAddr,
    idle: Mutex<Option<time::Instant>>,
    leave: Notify,
}

/// A connection inside [`Guests`], which gives its place back when dropped.
#[derive(Debug)]
pub(super) struct Guest {
    turn: Option<Turn>,
    stay: Arc<Stay>,
    staying: Arc<Mutex<Vec<Arc<Stay>>>>,
    left: Arc<Notify>,
}

impl Guests {
    pub(super) fn new(places: usize, from_one: usize) -> Self {
        Self {
            doorway: Doorway::new(places, from_one),
            from_one,
            staying: Arc::default(),
            left: Arc::default(),
        }
    }

    /// Lets a connection from `from` in, once an idle one left if there is no room. None when no
    /// room was made in time.
    pub(super) async fn enter(&self, from: IpAddr) -> Option<Guest> {
        time::timeout(ROOM_WAIT, async {
            loop {
                let mut left = std::pin::pin!(self.left.notified());
                left.as_mut().enable();
                if let Some(turn) = self.doorway.enter(from) {
                    return self.seated(turn, from);
                }
                self.ask_one_to_leave(from);
                left.await;
            }
        })
        .await
        .ok()
    }

    fn seated(&self, turn: Turn, from: IpAddr) -> Guest {
        let stay = Arc::new(Stay {
            from,
            idle: Mutex::new(None),
            leave: Notify::new(),
        });
        self.staying
            .lock()
            .expect("unpoisoned")
            .push(Arc::clone(&stay));
        Guest {
            turn: Some(turn),
            stay,
            staying: Arc::clone(&self.staying),
            left: Arc::clone(&self.left),
        }
    }

    fn ask_one_to_leave(&self, from: IpAddr) {
        let staying = self.staying.lock().expect("unpoisoned");
        let own_are_too_many =
            staying.iter().filter(|stay| stay.from == from).count() >= self.from_one;
        let longest = staying
            .iter()
            .filter(|stay| !own_are_too_many || stay.from == from)
            .filter_map(|stay| {
                let since = (*stay.idle.lock().expect("unpoisoned"))?;
                Some((stay.from != from, since, stay))
            })
            .min_by_key(|(other, since, _)| (*other, *since));
        if let Some((_, _, stay)) = longest {
            stay.busy();
            stay.leave.notify_one();
        }
    }
}

impl Stay {
    fn busy(&self) {
        *self.idle.lock().expect("unpoisoned") = None;
    }
}

impl Guest {
    /// The connection has a request to answer.
    pub(super) fn asks(&self) {
        self.stay.busy();
    }

    /// The connection was answered, and waits for its next request.
    pub(super) fn waits(&self) {
        *self.stay.idle.lock().expect("unpoisoned") = Some(time::Instant::now());
    }

    /// Resolves once another connection needs the place.
    pub(super) async fn asked_to_leave(&self) {
        self.stay.leave.notified().await;
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.staying
            .lock()
            .expect("unpoisoned")
            .retain(|stay| !Arc::ptr_eq(stay, &self.stay));
        drop(self.turn.take());
        self.left.notify_waiters();
    }
}

#[cfg(test)]
#[path = "guests.test.rs"]
mod tests;
