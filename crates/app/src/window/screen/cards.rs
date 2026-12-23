//! The browser's cards as the screen holds them: the fields and ticks the owner fills, and the
//! answers that go back when they press a button or put the card off.

use dotori_link::screen::ScreenLine;
use gpui::Context;
use gpui::prelude::*;
use serde_json::Value;
use serde_json::json;

use crate::window::input::TextInput;
use crate::words::words;

use super::ANSWERED_KEPT;
use super::CardKeep;
use super::CardShown;
use super::Mode;
use super::ScreenView;

impl ScreenView {
    /// The card dotori's browser shows now, with the fields the owner types into, unless the
    /// owner answered it here already.
    pub(crate) fn card(&self) -> Option<CardShown> {
        if self.down {
            return None;
        }
        let card = self.card.as_ref()?;
        let id = card.get("id").and_then(Value::as_u64)?;
        let text = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let named = |value: &Value| {
            Some((
                value.get("ref").and_then(Value::as_u64)?,
                text(value, "label"),
            ))
        };
        let list = |key: &str| {
            card.get(key)
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default()
        };
        match card.get("kind").and_then(Value::as_str) {
            Some("fill") => Some(CardShown::Fill {
                id,
                title: text(card, "title"),
                hint: Some(text(card, "hint")).filter(|hint| !hint.is_empty()),
                host: text(card, "host"),
                fields: self
                    .card_inputs
                    .iter()
                    .filter_map(|(at, input)| {
                        let field = list("fields")
                            .iter()
                            .find(|field| field.get("ref").and_then(Value::as_u64) == Some(*at))?;
                        Some((*at, text(field, "label"), input.clone()))
                    })
                    .collect(),
                checks: list("checks")
                    .iter()
                    .filter_map(named)
                    .map(|(at, label)| {
                        let on = self
                            .card_checks
                            .iter()
                            .any(|(check, on)| *check == at && *on);
                        (at, label, on)
                    })
                    .collect(),
                submit: card.get("submit").and_then(named)?,
                links: list("links").iter().filter_map(named).collect(),
                keep: self.card_keep.clone(),
            }),
            Some("log_in") => Some(CardShown::LogIn {
                id,
                site: text(card, "site"),
                accounts: list("accounts")
                    .iter()
                    .map(|account| {
                        account
                            .as_str()
                            .map_or_else(|| String::from(words().chat.without_id), str::to_owned)
                    })
                    .collect(),
                chosen: self.chosen,
                host: text(card, "host"),
                path: text(card, "path"),
                trust: self.trust,
            }),
            _ => None,
        }
    }

    /// Ticks or clears the checkbox `at` of the card.
    pub(crate) fn toggle_check(&mut self, at: u64, cx: &mut Context<Self>) {
        for (check, on) in &mut self.card_checks {
            if *check == at {
                *on = !*on;
            }
        }
        cx.notify();
    }

    /// Turns keeping the card's account in the vault on or off.
    pub(crate) fn toggle_keep(&mut self, cx: &mut Context<Self>) {
        if let Some(keep) = &mut self.card_keep {
            keep.on = !keep.on;
            cx.notify();
        }
    }

    /// Turns logging in to this account automatically from now on on or off.
    pub(crate) fn toggle_trust(&mut self, cx: &mut Context<Self>) {
        self.trust = !self.trust;
        cx.notify();
    }

    /// Presses the element `at` of the card: its button, which sends what the owner typed, or
    /// one of its links, which sends nothing typed.
    pub(crate) fn press_card(&mut self, at: u64, cx: &mut Context<Self>) {
        let Some(CardShown::Fill {
            id, submit, keep, ..
        }) = self.card()
        else {
            return;
        };
        let keep = match keep {
            Some(CardKeep { on: true, id }) if at == submit.0 => {
                json!({ "id": id.map(|id| id.read(cx).text().to_owned()) })
            }
            _ => Value::Null,
        };
        let values: Vec<Value> = if at == submit.0 {
            self.card_inputs
                .iter()
                .map(|(at, input)| json!({ "ref": at, "value": input.read(cx).text() }))
                .collect()
        } else {
            Vec::new()
        };
        let checks: Vec<Value> = if at == submit.0 {
            self.card_checks
                .iter()
                .map(|(at, on)| json!({ "ref": at, "on": on }))
                .collect()
        } else {
            Vec::new()
        };
        self.say(ScreenLine::Fill.line(
            json!({ "id": id, "press": at, "values": values, "checks": checks, "keep": keep }),
        ));
        self.close_card(id, cx);
    }

    /// Puts the card off, filling nothing.
    pub(crate) fn card_later(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.card_id() else {
            return;
        };
        self.say(ScreenLine::Fill.line(json!({ "id": id, "later": true })));
        self.close_card(id, cx);
    }

    /// Puts off what dotori asked the owner to do in the browser, unless they took it already.
    pub(crate) fn put_off_ask(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.asked else {
            return;
        };
        if matches!(self.mode, Mode::Owner | Mode::Waiting) {
            return;
        }
        self.say(ScreenLine::Ask.line(json!({ "id": id, "later": true })));
        self.asked = None;
        cx.notify();
    }

    /// Picks the account `chosen` of those the card lists.
    pub(crate) fn choose_account(&mut self, chosen: usize, cx: &mut Context<Self>) {
        self.chosen = chosen;
        cx.notify();
    }

    /// Lets dotori log in with the kept account, or not.
    pub(crate) fn allow_card(&mut self, allow: bool, cx: &mut Context<Self>) {
        let Some(id) = self.card_id() else {
            return;
        };
        self.say(ScreenLine::Fill.line(json!({
            "id": id,
            "allow": allow,
            "trust": allow && self.trust,
            "account": self.chosen,
        })));
        self.close_card(id, cx);
    }

    fn card_id(&self) -> Option<u64> {
        self.card
            .as_ref()
            .and_then(|card| card.get("id"))
            .and_then(Value::as_u64)
    }

    fn close_card(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.answered_cards.len() >= ANSWERED_KEPT {
            self.answered_cards.remove(0);
        }
        self.answered_cards.push(id);
        self.card = None;
        self.card_inputs.clear();
        self.card_checks.clear();
        self.card_keep = None;
        self.trust = false;
        cx.notify();
    }

    pub(super) fn take_card(&mut self, state: &Value, cx: &mut Context<Self>) {
        let card = state
            .get("card")
            .filter(|card| {
                card.is_object()
                    && !card
                        .get("id")
                        .and_then(Value::as_u64)
                        .is_some_and(|id| self.answered_cards.contains(&id))
            })
            .cloned();
        let id =
            |card: Option<&Value>| card.and_then(|card| card.get("id")).and_then(Value::as_u64);
        if id(card.as_ref()) != self.card_id() {
            let fields = |key: &str| {
                card.as_ref()
                    .and_then(|card| card.get(key))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            };
            self.card_inputs = fields("fields")
                .iter()
                .filter_map(|field| {
                    let at = field.get("ref").and_then(Value::as_u64)?;
                    let label = field
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let input = match field.get("kind").and_then(Value::as_str) {
                        Some("secret") => cx.new(|cx| TextInput::masked("", cx)),
                        Some("code") => cx.new(|cx| TextInput::new(label, cx)),
                        _ => cx.new(|cx| TextInput::new("", cx)),
                    };
                    Some((at, input))
                })
                .collect();
            self.card_checks = fields("checks")
                .iter()
                .filter_map(|check| {
                    Some((
                        check.get("ref").and_then(Value::as_u64)?,
                        check.get("on").and_then(Value::as_bool) == Some(true),
                    ))
                })
                .collect();
            self.card_keep = card
                .as_ref()
                .and_then(|card| card.get("keep"))
                .filter(|keep| keep.is_object())
                .map(|keep| CardKeep {
                    on: keep.get("on").and_then(Value::as_bool) == Some(true),
                    id: keep.get("ask_id").and_then(Value::as_str).map(|known| {
                        cx.new(|cx| {
                            let mut input = TextInput::new("", cx);
                            input.set_text(known, cx);
                            input
                        })
                    }),
                });
            self.trust = false;
            self.chosen = 0;
        }
        self.card = card;
    }
}
