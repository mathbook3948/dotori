//! What the other PCs say on their lines: messages passed on for others, routes and lines, the
//! book, and how each line stands for the settings window.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use serde_json::Value;
use serde_json::json;

use crate::peer::Book;
use crate::peer::now;
use crate::peer::route::Lines;

use super::BOOK;
use super::Heard;
use super::Hub;
use super::LinkState;
use super::SeenPeer;
use super::Way;
use super::encoded;

const LINES: &str = "lines";

fn said_lines(pc: &str, said: &Value) -> Option<Lines> {
    Some(Lines {
        pc: pc.to_owned(),
        seq: said.get("seq").and_then(Value::as_u64)?,
        linked: said
            .get("linked")
            .and_then(Value::as_array)?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    })
}

impl Hub {
    pub(super) fn hear_carried(&self, by: &str, carried: Value) {
        let (Some(from), Some(id)) = (
            carried.get("from").and_then(Value::as_str),
            carried.get("id").and_then(Value::as_u64),
        ) else {
            return;
        };
        let from = from.to_owned();
        if from == self.own || self.kept.lock().expect("unpoisoned").find(&from).is_none() {
            return;
        }
        if !self
            .routes
            .lock()
            .expect("unpoisoned")
            .first_time(&from, id)
        {
            return;
        }
        let to = carried.get("to").and_then(Value::as_str).map(str::to_owned);
        if let Some(to) = to.as_deref().filter(|to| *to != self.own) {
            if let Some(next) = self.way_to(to).filter(|next| next != by)
                && let Some(message) = encoded(&carried)
            {
                let room = carried
                    .get("room")
                    .and_then(Value::as_u64)
                    .and_then(|room| usize::try_from(room).ok());
                match room {
                    Some(room) => {
                        self.offer_on(&next, message, room);
                    }
                    None => {
                        self.put(&next, message);
                    }
                }
            }
            return;
        }
        if to.is_none()
            && let Some(message) = encoded(&carried)
        {
            let lines: Vec<String> = self
                .lines
                .lock()
                .expect("unpoisoned")
                .keys()
                .cloned()
                .collect();
            let routes = self.routes.lock().expect("unpoisoned");
            let passed: Vec<String> = lines
                .into_iter()
                .filter(|key| key != by && *key != from && !routes.links(&from, key))
                .collect();
            drop(routes);
            self.put_all(&message, |key| passed.iter().any(|passed| passed == key));
        }
        let Some(message) = carried.get("message").cloned() else {
            return;
        };
        if message.get("kind").and_then(Value::as_str) == Some(LINES) {
            if let Some(lines) = said_lines(&from, &message) {
                self.hear_lines(lines);
            }
            return;
        }
        let device = self.device_of(&from);
        let _ = self.heard.send(Heard {
            public_key: from,
            device,
            message,
        });
    }

    pub(super) fn hear_routes(&self, message: &Value) {
        let mut news = false;
        let mut outdated = false;
        for said in message
            .get("said")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(pc) = said.get("pc").and_then(Value::as_str) else {
                continue;
            };
            let Some(lines) = said_lines(pc, said) else {
                continue;
            };
            if pc == self.own {
                outdated |= self.said.fetch_max(lines.seq, Ordering::SeqCst) <= lines.seq;
                continue;
            }
            news |= self.routes.lock().expect("unpoisoned").heard(lines);
        }
        if outdated {
            self.lines_changed();
        } else if news {
            self.rerouted();
        }
    }

    fn hear_lines(&self, lines: Lines) {
        if self.routes.lock().expect("unpoisoned").heard(lines) {
            self.rerouted();
        }
    }

    pub(super) fn lines_changed(&self) {
        let (keys, seq) = {
            let lines = self.lines.lock().expect("unpoisoned");
            let keys: Vec<String> = lines.keys().cloned().collect();
            (keys, self.said.fetch_add(1, Ordering::SeqCst) + 1)
        };
        self.rerouted();
        self.broadcast(&json!({ "kind": LINES, "seq": seq, "linked": keys }));
    }

    fn rerouted(&self) {
        let mut reached = self.reached.lock().expect("unpoisoned");
        let lines: BTreeMap<String, u64> = self
            .lines
            .lock()
            .expect("unpoisoned")
            .iter()
            .map(|(key, line)| (key.clone(), line.id))
            .collect();
        let linked: BTreeSet<String> = lines.keys().cloned().collect();
        let found = self
            .routes
            .lock()
            .expect("unpoisoned")
            .reached(&self.own, &linked);
        let now: BTreeMap<String, Way> = found
            .into_iter()
            .map(|(key, by)| {
                let number = match lines.get(&key) {
                    Some(id) if by == key => *id,
                    _ => reached
                        .get(&key)
                        .filter(|way| way.by == by && !lines.contains_key(&key))
                        .map_or_else(
                            || self.next.fetch_add(1, Ordering::Relaxed),
                            |way| way.number,
                        ),
                };
                (key, Way { by, number })
            })
            .collect();
        let before = std::mem::replace(&mut *reached, now.clone());
        for (key, way) in &now {
            if !before.contains_key(key) && !lines.contains_key(key) {
                let _ = self.heard.send(Heard {
                    public_key: key.clone(),
                    device: self.device_of(key),
                    message: json!({ "kind": "linked" }),
                });
            }
            let via = (way.by != *key).then(|| way.by.clone());
            let same = before.get(key).is_some_and(|was| was.by == way.by);
            if !same || !self.seen_as(key, LinkState::Linked, via.as_ref()) {
                self.mark(key, LinkState::Linked, via);
            }
        }
        for key in before.keys().filter(|key| !now.contains_key(*key)) {
            self.mark(key, LinkState::Dropped, None);
        }
    }

    fn seen_as(&self, key: &str, state: LinkState, via: Option<&String>) -> bool {
        self.seen
            .lock()
            .expect("unpoisoned")
            .peers
            .get(key)
            .is_some_and(|seen| seen.state == state && seen.via.as_ref() == via)
    }

    pub(super) fn hear_book(&self, from: &str, message: &Value) {
        let Some(other) = message
            .get(BOOK)
            .and_then(|book| serde_json::from_value::<Book>(book.clone()).ok())
        else {
            return;
        };
        let Some(book) = self.edit_book(|book| book.merge(&other, &self.own, now())) else {
            return;
        };
        self.drop_unapproved(&book);
        self.share_changed(&book, Some(from));
    }

    pub(super) fn mark(&self, key: &str, state: LinkState, via: Option<String>) {
        self.seen.lock().expect("unpoisoned").peers.insert(
            key.to_owned(),
            SeenPeer {
                state,
                at: now(),
                via,
            },
        );
        let _ = self.write_seen();
    }

    pub(super) fn write_seen(&self) -> Result<(), String> {
        let seen = self.seen.lock().expect("unpoisoned").clone();
        self.config.keep.keep_seen(&seen)
    }
}
