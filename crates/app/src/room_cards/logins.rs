use std::sync::Arc;
use std::sync::atomic::Ordering;

use dotori_connectors::channel::card::Button;
use dotori_core::message::Audience;
use dotori_core::tool::Origin;
use dotori_mcp::card::Shown;
use serde_json::Value;

use crate::asked;
use crate::window::identity::Particle;
use crate::window::identity::called;
use crate::words::words;

use super::Answer;
use super::BrowserCall;
use super::Face;
use super::Key;
use super::MOST_ACCOUNTS;
use super::RoomCards;
use super::button;
use super::note_in;
use super::said;

fn logs_in(shown: &Value) -> bool {
    shown.get("keep").is_some_and(Value::is_object)
}

fn log_in(subject: &str, host: &str, site: &str, path: &str, ids: &[Option<String>]) -> Face {
    let accounts: Vec<String> = ids
        .iter()
        .take(MOST_ACCOUNTS)
        .map(|id| {
            asked::log_in_account(host, site, id.as_deref().unwrap_or(words().chat.without_id))
        })
        .collect();
    let label = if ids.len() > 1 {
        words().chat.choose_account
    } else {
        words().chat.account
    };
    let mut notes = vec![asked::log_in_note(subject, host, path)];
    if ids.len() > MOST_ACCOUNTS {
        notes.push((words().chat.rest_on_pc)());
    }
    (
        asked::log_in_title(host, site),
        vec![(String::from(label), accounts.join("\n"))],
        false,
        notes,
    )
}

fn log_in_choices(card: u64, ids: &[Option<String>]) -> Vec<(Button, Answer)> {
    let answer = |allow: bool, account: usize, trust: bool| Answer::LogIn {
        card,
        allow,
        account,
        trust,
    };
    let chat = &words().chat;
    let decline = (button(chat.decline, false), answer(false, 0, false));
    if ids.len() <= 1 {
        return vec![
            decline,
            (button(chat.log_in, true), answer(true, 0, false)),
            (
                button(chat.log_in_and_stop_asking, false),
                answer(true, 0, true),
            ),
        ];
    }
    ids.iter()
        .take(MOST_ACCOUNTS)
        .enumerate()
        .map(|(n, id)| {
            let label = match id {
                Some(id) => (chat.log_in_as)(id),
                None => String::from(chat.log_in_without_id),
            };
            (button(&label, true), answer(true, n, false))
        })
        .chain(std::iter::once(decline))
        .collect()
}

impl RoomCards {
    /// Starts a browser call that may show a card, asked for where `origin` says, and gives its
    /// ticket. The call carries the ticket to the browser, whose card carries it back.
    pub(crate) fn browser_asked(&self, origin: Option<Origin>) -> u64 {
        let ticket = self.next.fetch_add(1, Ordering::Relaxed);
        if let Some(origin) = origin.filter(|origin| self.room(origin).is_some()) {
            self.desk.lock().expect("unpoisoned").calls.insert(
                ticket,
                BrowserCall {
                    origin,
                    shown: None,
                },
            );
        }
        ticket
    }

    /// Takes the browser screen's state. A card the browser shows for a call asked for in a
    /// chat goes there: a log-in card with its buttons, and for a card that takes typed values
    /// only a note that the window shows it.
    pub(crate) fn browser_state(self: &Arc<Self>, state: &Value) {
        self.desk.lock().expect("unpoisoned").showing =
            state.get("card").is_some_and(Value::is_object)
                || state.get("asked").is_some_and(Value::is_string);
        let Some(shown) = state.get("card").filter(|card| card.is_object()) else {
            return;
        };
        let (Some(id), Some(ticket)) = (
            shown.get("id").and_then(Value::as_u64),
            shown.get("ticket").and_then(Value::as_u64),
        ) else {
            return;
        };
        let origin = {
            let mut desk = self.desk.lock().expect("unpoisoned");
            match desk.calls.get_mut(&ticket) {
                Some(call) if call.shown != Some(id) => {
                    call.shown = Some(id);
                    call.origin.clone()
                }
                _ => return,
            }
        };
        let Some(room) = self.room(&origin) else {
            return;
        };
        let text = |key: &str| {
            shown
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let host = text("host");
        match shown.get("kind").and_then(Value::as_str) {
            Some("log_in") => {
                let ids: Vec<Option<String>> = shown
                    .get("ids")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .map(|id| id.as_str().map(str::to_owned))
                    .collect();
                let (site, path) = (text("site"), text("path"));
                let face = log_in(&called(Particle::Subject), &host, &site, &path, &ids);
                let choices = log_in_choices(id, &ids);
                self.open(
                    Key::LogIn(ticket),
                    room,
                    origin.address.place,
                    origin.owner,
                    face,
                    choices,
                );
            }
            Some("fill") => {
                let note = if origin.audience == Some(Audience::Owner) {
                    (words().chat.card_on_pc)(&host, logs_in(shown))
                } else {
                    (words().chat.input_card_on_pc)()
                };
                note_in(room, origin.address.place, note);
            }
            _ => {}
        }
    }

    /// Whether the browser shows a card or an ask that waits for the owner, or a browser call
    /// asked for in a chat room may still show a card there.
    pub(crate) fn browser_waits(&self) -> bool {
        let desk = self.desk.lock().expect("unpoisoned");
        desk.showing || !desk.calls.is_empty()
    }

    /// Says in the chat what came of the browser call `ticket`, as `told` reads.
    pub(crate) fn browser_done(&self, ticket: u64, told: &str) {
        self.desk.lock().expect("unpoisoned").calls.remove(&ticket);
        let ok = match Shown::read(told) {
            Some((Shown::LoggedIn { .. }, _)) => Some(true),
            Some((Shown::Declined { .. }, _)) => Some(false),
            _ => None,
        };
        self.settle(Key::LogIn(ticket), |owner| said(owner, ok));
    }
}
