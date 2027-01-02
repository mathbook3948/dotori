//! What the other PCs say on their lines: messages passed on for others, routes and lines, the
//! book, and how each line stands for the settings window.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;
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
use super::News;
use super::ROUTES;
use super::Seen;
use super::SeenPeer;
use super::Way;
use super::encoded;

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

pub(super) fn routes(said: &[Lines]) -> Option<Arc<[u8]>> {
    let said: Vec<Value> = said
        .iter()
        .map(|lines| json!({ "pc": lines.pc, "seq": lines.seq, "linked": lines.linked }))
        .collect();
    encoded(&json!({ "kind": ROUTES, "said": said }))
}

impl Hub {
    pub(super) fn hear_carried(&self, by: &str, line: u64, carried: Value) {
        let (Some(from), Some(to), Some(id)) = (
            carried.get("from").and_then(Value::as_str),
            carried.get("to").and_then(Value::as_str),
            carried.get("id").and_then(Value::as_u64),
        ) else {
            return;
        };
        let from = from.to_owned();
        if from == self.own || self.known().find(&from).is_none() {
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
        if to != self.own {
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
        let Some(message) = carried.get("message").cloned() else {
            return;
        };
        let device = self.device_of(&from);
        let _ = self.heard.send(Heard {
            public_key: from,
            device,
            line,
            message,
        });
    }

    pub(super) fn hear_routes(&self, by: &str, message: &Value) {
        let mut news = Vec::new();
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
            if self.routes.lock().expect("unpoisoned").heard(lines.clone()) {
                news.push(lines);
            }
        }
        if !news.is_empty() {
            self.share_routes(&news, Some(by));
        }
        if outdated {
            self.lines_changed();
        } else if !news.is_empty() {
            self.rerouted();
        }
    }

    pub(super) fn lines_changed(&self) {
        let lines = {
            let lines = self.lines.lock().expect("unpoisoned");
            Lines {
                pc: self.own.clone(),
                seq: self.said.fetch_add(1, Ordering::SeqCst) + 1,
                linked: lines.keys().cloned().collect(),
            }
        };
        self.rerouted();
        self.share_routes(&[lines], None);
    }

    fn share_routes(&self, said: &[Lines], except: Option<&str>) {
        let Some(message) = routes(said) else {
            return;
        };
        self.lines.lock().expect("unpoisoned").retain(|key, line| {
            Some(key.as_str()) == except || line.outbox.put(Arc::clone(&message))
        });
    }

    pub(super) fn rerouted(&self) {
        let mut reached = self.reached.lock().expect("unpoisoned");
        let lines: BTreeMap<String, u64> = self
            .lines
            .lock()
            .expect("unpoisoned")
            .iter()
            .map(|(key, line)| (key.clone(), line.id))
            .collect();
        let linked: BTreeSet<String> = lines.keys().cloned().collect();
        let mut found = self
            .routes
            .lock()
            .expect("unpoisoned")
            .reached(&self.own, &linked);
        let book = self.known();
        found.retain(|key, _| book.find(key).is_some());
        let now: BTreeMap<String, Way> = found
            .into_iter()
            .map(|(key, by)| {
                let number = match lines.get(&key) {
                    Some(id) if by == key => *id,
                    _ => reached.get(&key).filter(|way| way.by == by).map_or_else(
                        || self.next.fetch_add(1, Ordering::SeqCst),
                        |way| way.number,
                    ),
                };
                (key, Way { by, number })
            })
            .collect();
        let before = std::mem::replace(&mut *reached, now.clone());
        if now.keys().any(|key| !before.contains_key(key)) {
            self.arrivals.send_replace(());
        }
        if !now.keys().eq(before.keys()) {
            self.reach.send_replace(());
        }
        for (key, way) in &now {
            if !before.contains_key(key) && !lines.contains_key(key) {
                let _ = self.heard.send(Heard {
                    public_key: key.clone(),
                    device: self.device_of(key),
                    line: way.number,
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
        let Some(book) = self.learn(News::Book {
            other,
            own: self.own.clone(),
            from: from.to_owned(),
            at: now(),
        }) else {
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
        self.unsaved.notify_one();
    }

    pub(super) fn seen_now(&self) -> Seen {
        let removed = self.known().removed;
        let mut seen = self.seen.lock().expect("unpoisoned");
        seen.peers.retain(|key, _| !removed.contains(key));
        seen.clone()
    }
}
