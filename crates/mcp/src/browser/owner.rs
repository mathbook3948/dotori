//! The owner's side of the browser: showing the page in the chat window, taking it over and
//! handing it back, the input the owner sends, and asking the owner for help.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use dotori_core::tool::Told;
use dotori_link::screen::ScreenLine;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::time;

use super::ASK_WAIT;
use super::Back;
use super::Browser;
use super::Left;
use super::Shown;
use super::answer_auth;
use super::fit_in;
use super::launch::Running;
use super::page::Page;
use super::page::in_world;
use super::screencast;
use super::tabs::OpenTab;
use crate::Tab;
use crate::card;
use crate::cdp::Cdp;
use crate::screen::Ask;
use crate::screen::Fit;
use crate::trail;

impl Browser {
    pub(super) async fn listen(self: Arc<Self>, mut asks: mpsc::UnboundedReceiver<Ask>) {
        while let Some(ask) = asks.recv().await {
            let done = match ask {
                Ask::Watch(on) => {
                    if !on {
                        self.gave.send_modify(|gave| *gave += 1);
                    }
                    if !on && self.give_back(Back::Closed).await {
                        self.screen.update(json!({ "mode": "idle" }));
                    }
                    self.cast(on).await
                }
                Ask::Take => {
                    if !self.taking.swap(true, Ordering::SeqCst) {
                        let browser = Arc::clone(&self);
                        let since = *self.gave.borrow();
                        tokio::spawn(async move {
                            if let Err(error) = browser.take(since).await {
                                browser.screen.update(json!({ "error": error }));
                            }
                            browser.taking.store(false, Ordering::SeqCst);
                        });
                    }
                    Ok(())
                }
                Ask::Give(ask) => {
                    self.gave.send_modify(|gave| *gave += 1);
                    if !self.give_back(Back::Given).await
                        && let Some(ask) = ask
                    {
                        self.left.send_replace((ask, Left::Closed));
                    }
                    self.screen.update(json!({ "mode": "idle", "error": null }));
                    Ok(())
                }
                Ask::Input(input) if ScreenLine::of(&input) == Some(ScreenLine::Auth) => {
                    self.auth(&input).await
                }
                Ask::Input(input)
                    if ScreenLine::of(&input) == Some(ScreenLine::Ask)
                        && input.get("later").and_then(Value::as_bool) == Some(true) =>
                {
                    if let Some(ask) = input.get("id").and_then(Value::as_u64) {
                        self.left.send_replace((ask, Left::Later));
                    }
                    Ok(())
                }
                Ask::Input(input) if ScreenLine::of(&input) == Some(ScreenLine::Fill) => {
                    self.answer_card(&input);
                    Ok(())
                }
                Ask::Input(input) => {
                    if self.owner.lock().await.is_some() {
                        self.owner_input(&input).await
                    } else {
                        Ok(())
                    }
                }
            };
            if let Err(error) = done {
                self.screen.update(json!({ "error": error }));
            }
        }
    }

    async fn cast(&self, on: bool) -> Result<(), String> {
        let shown = self.shown.lock().expect("unpoisoned").clone();
        let Some(shown) = shown else {
            return Ok(());
        };
        let (cdp, session) = (shown.cdp.clone(), shown.session());
        let (method, params) = if on {
            ("Page.startScreencast", screencast(self.screen.fit()))
        } else {
            ("Page.stopScreencast", json!({}))
        };
        cdp.send(method, params, Some(&session)).await.map(drop)
    }

    async fn take(&self, since: u64) -> Result<(), String> {
        let mut gave = self.gave.subscribe();
        if self.owner.lock().await.is_some() {
            self.screen.update(json!({ "mode": "owner" }));
            return Ok(());
        }
        self.screen.update(json!({ "mode": "waiting" }));
        let tab = self
            .shown_tab()
            .map_or(Tab::Main, |shown| shown.tab.clone());
        let (running, open) = match self.open(&tab).await {
            Ok(opened) => opened,
            Err(error) => {
                self.screen.update(json!({ "mode": "idle" }));
                return Err(error);
            }
        };
        self.show(&running, &open, true).await;
        let held = tokio::select! {
            held = Arc::clone(&open.acting).lock_owned() => held,
            _ = gave.wait_for(|now| *now != since) => {
                self.screen.update(json!({ "mode": "idle" }));
                return Ok(());
            }
        };
        let mut owner = self.owner.lock().await;
        if *self.gave.borrow() != since {
            drop(held);
            self.screen.update(json!({ "mode": "idle" }));
            return Ok(());
        }
        self.held.send_replace(Some(open.tab.clone()));
        self.show(&running, &open, true).await;
        *owner = Some((open, held));
        drop(owner);
        self.leave_owner_footprint(trail::TAKEOVER).await;
        self.screen
            .update(json!({ "mode": "owner", "asked": null, "error": null }));
        Ok(())
    }

    async fn owner_input(&self, input: &Value) -> Result<(), String> {
        let shown = self.shown.lock().expect("unpoisoned").clone();
        let Some(shown) = shown else {
            return Ok(());
        };
        let (cdp, session) = (shown.cdp.clone(), shown.session());
        if ScreenLine::of(input) == Some(ScreenLine::Pick) {
            return self.pick(&cdp, &session, input).await;
        }
        if ScreenLine::of(input) == Some(ScreenLine::Size) {
            self.sizes.send_replace(Fit::of(input));
            return Ok(());
        }
        if dialog_of(&shown.tab).is_some() {
            return Ok(());
        }
        if ScreenLine::of(input) == Some(ScreenLine::Mouse)
            && input.get("event").and_then(Value::as_str) == Some("down")
        {
            let x = input.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let y = input.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            let found = in_world(&cdp, &session, &format!("({PICKABLE})({x}, {y})")).await?;
            if let Some(picker) = found.as_object() {
                let mut picker = picker.clone();
                picker.insert(String::from("x"), json!(x));
                picker.insert(String::from("y"), json!(y));
                self.screen.update(json!({ "picker": picker }));
                return Ok(());
            }
        }
        if let Some((method, params)) = owner_event(input) {
            cdp.post(method, params, Some(&session))?;
        }
        Ok(())
    }

    pub(super) async fn auth(&self, input: &Value) -> Result<(), String> {
        let Some(id) = input.get("id").and_then(Value::as_u64) else {
            return Ok(());
        };
        let login = {
            let mut logins = self.logins.lock().expect("unpoisoned");
            let login = logins.take(id);
            self.screen.update(json!({ "login": logins.shown() }));
            login
        };
        let Some(login) = login else {
            return Ok(());
        };
        let given = match (
            input.get("username").and_then(Value::as_str),
            input.get("password").and_then(Value::as_str),
        ) {
            (Some(username), Some(password))
                if input.get("cancel").and_then(Value::as_bool) != Some(true) =>
            {
                Some((username, password))
            }
            _ => None,
        };
        answer_auth(&login, given).await
    }

    fn answer_card(&self, input: &Value) {
        let Some((id, answer)) = card::answer_of(input) else {
            return;
        };
        let waiting = {
            let mut card = self.card.lock().expect("unpoisoned");
            if card.as_ref().is_none_or(|waiting| waiting.id != id) {
                return;
            }
            card.take()
        };
        self.screen.update(json!({ "card": null }));
        if let Some(waiting) = waiting {
            let _ = waiting.answer.send(answer);
        }
    }

    pub(super) fn card_seen(&self) -> Result<(), String> {
        if self.screen.watched() {
            Ok(())
        } else {
            Err(String::from(NO_WINDOW))
        }
    }

    pub(super) async fn ask_owner(&self, reason: &str) -> String {
        let mut asked = self.asked.subscribe();
        self.asked.send_modify(|asked| *asked += 1);
        let ask = *asked.borrow_and_update();
        let mut handed = self.handed.subscribe();
        let (since, _) = *handed.borrow_and_update();
        let mut left = self.left.subscribe();
        self.asking.store(ask, Ordering::SeqCst);
        self.show_main().await;
        self.screen.update(json!({ "asked": reason, "ask": ask }));
        let told = tokio::select! {
            back = time::timeout(ASK_WAIT, handed.wait_for(|(now, _)| *now != since)) => match back {
                Ok(back) => if back.is_ok_and(|back| back.1 == Back::Closed) {
                    windows_closed_told()
                } else {
                    handed_back_told()
                },
                Err(_) => {
                    self.screen.update(json!({ "asked": null }));
                    Told::happened(format!(
                        "The owner did not hand the browser back within {} minutes.",
                        ASK_WAIT.as_secs() / 60
                    ))
                    .next(
                        "You will not hear when they do, so ask them whether they are done \
                         before you use the browser.",
                    )
                    .text()
                }
            },
            _ = asked.wait_for(|now| *now != ask) => String::from(ASKED_AGAIN),
            how = left.wait_for(|(left, _)| *left == ask) => {
                self.screen.update(json!({ "asked": null }));
                match how.map(|how| how.1) {
                    Ok(Left::Closed) => closed_before_taken_told(),
                    _ => put_off_told(),
                }
            }
        };
        let _ = self
            .asking
            .compare_exchange(ask, 0, Ordering::SeqCst, Ordering::SeqCst);
        told
    }

    fn pinned(&self) -> bool {
        self.card_waits()
            || self.asking.load(Ordering::SeqCst) != 0
            || self.taking.load(Ordering::SeqCst)
            || self.held.borrow().is_some()
    }

    pub(super) async fn show_main(&self) {
        let running = self.running.lock().await.clone();
        if let Some(running) = running
            && let Some(main) = running.tabs.of_tab(&Tab::Main)
        {
            self.show(&running, &main, true).await;
        }
    }

    pub(super) fn shown_tab(&self) -> Option<Arc<OpenTab>> {
        self.shown
            .lock()
            .expect("unpoisoned")
            .as_ref()
            .map(|shown| Arc::clone(&shown.tab))
    }

    pub(super) async fn show(&self, running: &Running, open: &Arc<OpenTab>, force: bool) {
        let showing = self.showing.lock().await;
        let before = {
            let mut shown = self.shown.lock().expect("unpoisoned");
            if shown
                .as_ref()
                .is_some_and(|now| Arc::ptr_eq(&now.tab, open))
            {
                return;
            }
            let elsewhere = self
                .held
                .borrow()
                .as_ref()
                .is_some_and(|held| *held != open.tab);
            if shown.is_some() && (elsewhere || (!force && self.pinned())) {
                return;
            }
            shown.replace(Shown {
                cdp: Arc::clone(&running.cdp),
                tab: Arc::clone(open),
            })
        };
        if let Some(before) = &before {
            before.tab.shown.store(false, Ordering::SeqCst);
        }
        let popup = open.has_popup();
        let chooser = open.chooser.lock().expect("unpoisoned").clone();
        open.shown_on(&self.screen, json!({ "popup": popup, "picker": chooser }));
        if self.screen.watched() {
            if let Some(before) = before {
                let _ = running
                    .cdp
                    .send("Page.stopScreencast", json!({}), Some(&before.session()))
                    .await;
            }
            if let Err(error) = running
                .cdp
                .send(
                    "Page.startScreencast",
                    screencast(self.screen.fit()),
                    Some(&open.session_shown()),
                )
                .await
            {
                self.screen.update(json!({ "error": error }));
            }
        }
        drop(showing);
        let page = Page::new(running, open);
        if let Ok(url) = page.evaluate("location.href").await
            && open.shown.load(Ordering::SeqCst)
        {
            self.screen.update(json!({ "url": url }));
        }
    }

    pub(super) fn working(&self, on: bool) {
        let mut working = self.working.lock().expect("unpoisoned");
        if on {
            *working += 1;
        } else {
            *working = working.saturating_sub(1);
        }
        let free = !self.taking.load(Ordering::SeqCst) && self.held.borrow().is_none();
        if free {
            let mode = if *working > 0 { "agent" } else { "idle" };
            self.screen.update(json!({ "mode": mode }));
        }
    }

    async fn fit(&self, cdp: &Cdp, session: &str, fit: Option<Fit>) -> Result<(), String> {
        if !self.screen.set_fit(fit) {
            return Ok(());
        }
        match fit {
            Some(fit) => {
                fit_in(cdp, session, fit).await?;
            }
            None => {
                cdp.send(
                    "Emulation.clearDeviceMetricsOverride",
                    json!({}),
                    Some(session),
                )
                .await?;
            }
        }
        if self.screen.watched() {
            cdp.send("Page.stopScreencast", json!({}), Some(session))
                .await?;
            cdp.send("Page.startScreencast", screencast(fit), Some(session))
                .await?;
        }
        Ok(())
    }

    pub(super) async fn follow_sizes(self: Arc<Self>) {
        let mut sizes = self.sizes.subscribe();
        while sizes.changed().await.is_ok() {
            loop {
                let fit = *sizes.borrow_and_update();
                let Some(behind) = self.fit_or_wait(fit).await else {
                    break;
                };
                let closed = behind.dialog_moved.notified();
                tokio::pin!(closed);
                closed.as_mut().enable();
                if dialog_of(&behind).is_none() {
                    continue;
                }
                tokio::select! {
                    () = closed => {}
                    changed = sizes.changed() => {
                        if changed.is_err() {
                            return;
                        }
                    }
                }
            }
        }
    }

    async fn fit_or_wait(&self, fit: Option<Fit>) -> Option<Arc<OpenTab>> {
        let owner = self.owner.lock().await;
        owner.as_ref()?;
        let shown = self.shown.lock().expect("unpoisoned").clone()?;
        let asked = shown.tab.dialog_moved.notified();
        tokio::pin!(asked);
        asked.as_mut().enable();
        if dialog_of(&shown.tab).is_some() {
            return Some(Arc::clone(&shown.tab));
        }
        let before = self.screen.fit();
        let session = shown.session();
        tokio::select! {
            fitted = self.fit(&shown.cdp, &session, fit) => {
                if let Err(error) = fitted {
                    self.screen.update(json!({ "error": error }));
                }
                None
            }
            () = asked => {
                self.screen.set_fit(before);
                Some(Arc::clone(&shown.tab))
            }
        }
    }

    async fn unfit(&self) {
        let shown = self.shown.lock().expect("unpoisoned").clone();
        let Some(shown) = shown else {
            self.screen.set_fit(None);
            return;
        };
        let cdp = Arc::clone(&shown.cdp);
        if shown.tab.has_popup() {
            let _ = cdp
                .send(
                    "Emulation.clearDeviceMetricsOverride",
                    json!({}),
                    Some(&shown.tab.own.session),
                )
                .await;
        }
        if let Err(error) = self.fit(&cdp, &shown.session(), None).await {
            eprintln!("dotori: the page was not laid out at its own size again: {error}");
        }
    }

    async fn give_back(&self, back: Back) -> bool {
        let Some(held) = self.owner.lock().await.take() else {
            return false;
        };
        self.held.send_replace(None);
        if let Some(dialog) = dialog_of(&held.0) {
            held.0.chooser.lock().expect("unpoisoned").take();
            self.screen.update(json!({ "picker": null }));
            let shown = self.shown.lock().expect("unpoisoned").clone();
            if let (Some(shown), Some(at)) = (shown, dialog.get("session").and_then(Value::as_str))
            {
                let _ = shown
                    .cdp
                    .send(
                        "Page.handleJavaScriptDialog",
                        json!({ "accept": false }),
                        Some(at),
                    )
                    .await;
            }
        }
        self.unfit().await;
        self.leave_owner_footprint(trail::RETURN).await;
        drop(held);
        self.note_login_change();
        self.hand_back(back);
        true
    }

    fn hand_back(&self, back: Back) {
        self.handed.send_modify(|(handed, how)| {
            *handed += 1;
            *how = back;
        });
    }
}

pub(super) const ASKED_AGAIN: &str = "You asked the owner again, so this ask ended; the newer one tells you \
                           when they hand the browser back.";

const NO_WINDOW: &str = "No dotori chat window is open on any of the owner's PCs, so the owner \
                         cannot see a card. Ask the owner to open the dotori window on one of their PCs \
                         and to ask you again; while none is open no card shows on Telegram, Slack or \
                         Discord either.";

pub(super) fn handed_back_told() -> String {
    Told::happened("The owner handed the browser back.")
        .next("Read the page to see what they did, then go on with what you were doing.")
        .text()
}

pub(super) fn windows_closed_told() -> String {
    Told::happened(
        "The owner closed every dotori window while they held the browser, so it came back; \
         they may not be done.",
    )
    .next("Read the page, and ask them in the chat if it is unclear.")
    .text()
}

pub(super) fn closed_before_taken_told() -> String {
    Told::happened(
        "The owner closed the browser window before the browser was theirs, so nothing was done \
         there.",
    )
    .next("Read the page, and ask them in the chat if it is unclear.")
    .text()
}

pub(super) fn put_off_told() -> String {
    Told::happened("The owner put this off without taking the browser, so nothing was done there.")
        .next("Do not ask them again until they ask you to; go on with what they say in the chat.")
        .text()
}

pub(super) const PICKABLE: &str = "(x, y) => {
  const el = document.elementFromPoint(x, y);
  const select = el && el.closest('select');
  if (select && !select.disabled) {
    select.focus();
    return { kind: 'select', multiple: select.multiple, selected: select.selectedIndex,
      options: Array.from(select.options).map((o) => ({ label: o.label || o.text, disabled: o.disabled })) };
  }
  const input = el && el.closest('input');
  if (input && !input.disabled && ['date', 'time', 'datetime-local', 'month', 'week', 'color'].includes(input.type)) {
    input.focus();
    return { kind: 'value', type: input.type, value: input.value };
  }
  return null;
}";

/// The DevTools input event for what a chat window sent while the owner holds the browser.
pub(crate) fn owner_event(input: &Value) -> Option<(&'static str, Value)> {
    let number = |name: &str| input.get(name).and_then(Value::as_f64).unwrap_or(0.0);
    let modifiers = input.get("modifiers").and_then(Value::as_i64).unwrap_or(0);
    match ScreenLine::of(input)? {
        ScreenLine::Mouse => {
            let kind = match input.get("event").and_then(Value::as_str)? {
                "move" => "mouseMoved",
                "down" => "mousePressed",
                "up" => "mouseReleased",
                _ => return None,
            };
            let button = input
                .get("button")
                .and_then(Value::as_str)
                .unwrap_or("none");
            Some((
                "Input.dispatchMouseEvent",
                json!({
                    "type": kind,
                    "x": number("x"),
                    "y": number("y"),
                    "button": button,
                    "clickCount": number("clicks").max(if kind == "mouseMoved" { 0.0 } else { 1.0 }),
                    "modifiers": modifiers
                }),
            ))
        }
        ScreenLine::Wheel => Some((
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseWheel",
                "x": number("x"),
                "y": number("y"),
                "deltaX": number("dx"),
                "deltaY": number("dy"),
                "modifiers": modifiers
            }),
        )),
        ScreenLine::Key => {
            let key = input.get("key").and_then(Value::as_str)?;
            let text = input
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let kind = match (input.get("event").and_then(Value::as_str)?, text.is_empty()) {
                ("down", true) => "rawKeyDown",
                ("down", false) => "keyDown",
                ("up", _) => "keyUp",
                _ => return None,
            };
            let mut event = json!({
                "type": kind,
                "key": key,
                "windowsVirtualKeyCode": number("code"),
                "modifiers": modifiers
            });
            if kind == "keyDown" {
                event["text"] = json!(text);
            }
            let command = match key.to_ascii_lowercase().as_str() {
                "a" => Some("selectAll"),
                "c" => Some("copy"),
                "x" => Some("cut"),
                "z" if modifiers & 8 != 0 => Some("redo"),
                "z" => Some("undo"),
                "y" => Some("redo"),
                _ => None,
            };
            if kind == "rawKeyDown"
                && modifiers & (2 | 4) != 0
                && let Some(command) = command
            {
                event["commands"] = json!([command]);
            }
            Some(("Input.dispatchKeyEvent", event))
        }
        ScreenLine::Text => Some((
            "Input.insertText",
            json!({ "text": input.get("text").and_then(Value::as_str)? }),
        )),
        ScreenLine::Compose => {
            let text = input.get("text").and_then(Value::as_str)?;
            let end = text.encode_utf16().count();
            Some((
                "Input.imeSetComposition",
                json!({ "text": text, "selectionStart": end, "selectionEnd": end }),
            ))
        }
        _ => None,
    }
}

fn dialog_of(open: &OpenTab) -> Option<Value> {
    open.chooser
        .lock()
        .expect("unpoisoned")
        .clone()
        .filter(|chooser| chooser.get("kind").and_then(Value::as_str) == Some("dialog"))
}
