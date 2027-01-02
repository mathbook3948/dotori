//! Names the places of other channels' lines for the windows here. A place is asked of its
//! channel when a line first shows it, and every place still shown is asked again now and then,
//! so a rename reaches the windows. A place its channel cannot name is told as unnamed, so a
//! window stops waiting for it.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::channel::DECISION;
use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::card::Cards;
use dotori_core::message::CHECK_IN;
use dotori_core::message::Place;
use dotori_link::room::RoomName;
use dotori_link::window::ToWindow;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinSet;
use tokio::time;

use crate::routines::ROUTINE;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Timing {
    pub(crate) again: Duration,
    pub(crate) wait: Duration,
}

impl Timing {
    pub(crate) const DEFAULT: Self = Self {
        again: Duration::from_secs(60),
        wait: Duration::from_secs(10),
    };
}

type Key = (String, String);

pub(crate) async fn follow(app: Arc<AppChannel>, chats: Vec<Arc<dyn Cards>>, timing: Timing) {
    let mut published = app.published();
    let mut told: HashMap<Key, Option<RoomName>> = HashMap::new();
    let mut asked: HashSet<Key> = HashSet::new();
    let mut answers: JoinSet<(Key, Option<RoomName>)> = JoinSet::new();
    let mut again = time::interval(timing.again);
    again.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    loop {
        let fresh: Vec<Key> = tokio::select! {
            got = published.recv() => match got {
                Ok(published) => traffic(&published.line)
                    .filter(|key| !told.contains_key(key))
                    .into_iter()
                    .collect(),
                Err(RecvError::Lagged(_)) => Vec::new(),
                Err(RecvError::Closed) => return,
            },
            _ = again.tick() => {
                let shown = app.shown_places();
                told.retain(|key, _| shown.contains(key));
                shown.into_iter().filter(|(channel, _)| named(channel)).collect()
            }
            Some(answer) = answers.join_next() => {
                if let Ok((key, room)) = answer {
                    asked.remove(&key);
                    if told.get(&key) != Some(&room) {
                        told.insert(key.clone(), room.clone());
                        app.named(key.0, key.1, room);
                    }
                }
                Vec::new()
            }
        };
        for key in fresh {
            if !asked.insert(key.clone()) {
                continue;
            }
            let chat = chats
                .iter()
                .find(|chat| chat.id().as_str() == key.0)
                .cloned();
            answers.spawn(async move {
                let room = match chat {
                    Some(chat) => time::timeout(timing.wait, chat.room(Place::new(key.1.clone())))
                        .await
                        .ok()
                        .flatten(),
                    None => None,
                };
                (key, room)
            });
        }
    }
}

fn traffic(line: &str) -> Option<Key> {
    match serde_json::from_str(line) {
        Ok(ToWindow::Traffic { channel, place, .. }) if named(&channel) => Some((channel, place)),
        _ => None,
    }
}

fn named(channel: &str) -> bool {
    ![DECISION, ROUTINE, CHECK_IN, crate::topics::TOPIC].contains(&channel)
}

#[cfg(test)]
#[path = "room_names.test.rs"]
mod tests;
