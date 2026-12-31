//! The settings window's card for the owner's other PCs: an invite code to hand out and the PCs
//! linked so far. A PC joins only from the greeting, so two PCs already in use never merge their
//! memos by accident.

use std::time::Duration;

use dotori_connectors::peer::Book;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::Seen;
use dotori_connectors::peer::now;
use dotori_link::Code;
use dotori_secret::Secret;
use gpui::App;
use gpui::Context;
use gpui::Entity;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::home::Home;
use crate::joining::shown_name;
use crate::page::Page;
use crate::pc_store::PcStore;
use crate::pc_store::Web;
use crate::peers;
use crate::peers::Reach;
use crate::peers::Route;
use crate::settings::Settings;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::modal::Modal;
use crate::window::parts::Copied;
use crate::window::parts::add_button;
use crate::window::removal::Asks;
use crate::window::theme::Theme;
use crate::window::tokens::GROUP_GAP;
use crate::words::words;

const INVITE: &str = "invite";

const INVITE_OPEN: u64 = 10 * 60;
const REFRESH: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guest {
    App,
    Browser,
}

pub(crate) struct PcsView {
    home: Home,
    settings: Settings,
    pub(super) name: Entity<TextInput>,
    book: Book,
    seen: Seen,
    reaches: Vec<Reach>,
    via: Option<Route>,
    invite: Option<(Secret<String>, u64)>,
    invited_at: Option<u64>,
    guest: Option<Guest>,
    guest_slid: Option<(usize, usize)>,
    flips: Option<usize>,
    web_flips: Option<usize>,
    has_page: fn() -> bool,
    web: Web,
    copied: Copied,
    pub(super) note: Option<Result<SharedString, SharedString>>,
    pub(super) ask: Option<Modal>,
    _refresh: Task<()>,
}

impl Asks for PcsView {
    fn question(&mut self) -> &mut Option<Modal> {
        &mut self.ask
    }
}

impl PcsView {
    pub(crate) fn new(home: Home, settings: Settings, cx: &mut Context<Self>) -> Self {
        let refresh = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                if view.update(cx, |view, cx| view.reload(cx)).is_err() {
                    return;
                }
            }
        });
        let name = cx.new(|cx| {
            let mut input = TextInput::new(peers::unnamed(), cx);
            if let Some(name) = settings.pc.as_ref().and_then(|pc| pc.name.clone()) {
                input.set_text(&name, cx);
            }
            input
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        let mut view = Self {
            reaches: peers::reaches(),
            via: None,
            name,
            home,
            settings,
            book: Book::default(),
            seen: Seen::default(),
            invite: None,
            invited_at: None,
            guest: None,
            guest_slid: None,
            flips: None,
            web_flips: None,
            has_page: || Page::of_this_build() != Page::Never,
            web: Web::Waiting,
            copied: Copied::default(),
            note: None,
            ask: None,
            _refresh: refresh,
        };
        view.reload(cx);
        view
    }

    #[cfg(test)]
    pub(super) fn shown_code(&self) -> Option<String> {
        self.invite.as_ref().map(|(code, _)| code.expose().clone())
    }

    /// The name typed for this PC, or nothing when the field is empty.
    pub(crate) fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).text().trim().to_owned()
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let store = PcStore::new(&self.home);
        let book = store.book().unwrap_or_default();
        let seen = store.seen();
        if let Some((_, until)) = &self.invite
            && (*until <= now() || store.invite().is_none())
        {
            self.invite = None;
        }
        self.web = store.web();
        if let Ok(settings) = Settings::load(&self.home.settings()) {
            self.settings.peers = settings.peers;
        }
        match peers::close_opened_reach(&self.home, now()) {
            Ok(Some(settings)) => {
                self.settings.peers = settings.peers;
                self.reaches = peers::reaches();
            }
            Ok(None) => {}
            Err(error) => self.note = Some(Err(SharedString::from(error))),
        }
        if let Some(at) = self.invited_at
            && let Some(joined) = book.peers.iter().find(|peer| {
                peer.since >= at
                    && !self
                        .book
                        .peers
                        .iter()
                        .any(|known| known.public_key == peer.public_key)
            })
        {
            self.invited_at = None;
            self.note = Some(Ok(SharedString::from((words().pcs.joined)(&shown_name(
                &joined.name,
                &joined.device,
            )))));
        }
        if book != self.book || seen != self.seen {
            self.book = book;
            self.seen = seen;
        }
        cx.notify();
    }

    fn make_invite(&mut self, cx: &mut Context<Self>) {
        match self.issue() {
            Ok(invite) => {
                let code = invite.0.expose().clone();
                self.invite = Some(invite);
                self.note = None;
                Copied::copy(
                    self,
                    |view| &mut view.copied,
                    format!("{INVITE}-copy"),
                    code,
                    cx,
                );
            }
            Err(error) => self.note = Some(Err(SharedString::from(error))),
        }
        cx.notify();
    }

    fn issue(&mut self) -> Result<(Secret<String>, u64), String> {
        let store = PcStore::new(&self.home);
        let identity = store.identity()?;
        self.reaches = peers::reaches();
        let made = now();
        let until = made + INVITE_OPEN;
        let secret = store.open_invite(until)?;
        let code = Code {
            public_key: identity.public,
            secret,
            addresses: peers::offered(self.via, &self.reaches),
        };
        if self.guest() == Guest::Browser {
            let link = code.link().ok_or(words().pcs.invite_without_address)?;
            self.invited_at = Some(made);
            return Ok((link, until));
        }
        let opened = !self.reachable() || store.reach_opened_until().is_some();
        let reached = self.reach(true).and_then(|()| {
            if opened {
                store.keep_reach_opened(Some(until))?;
            }
            Ok(())
        });
        if let Err(error) = reached {
            store.close_invite();
            return Err(error);
        }
        self.invited_at = Some(made);
        Ok((code.write(), until))
    }

    fn close_invite(&mut self) {
        self.invite = None;
        match peers::close_opened_reach(&self.home, now()) {
            Ok(Some(settings)) => {
                self.settings.peers = settings.peers;
                self.reaches = peers::reaches();
            }
            Ok(None) => {}
            Err(error) => self.note = Some(Err(SharedString::from(error))),
        }
    }

    fn reachable(&self) -> bool {
        self.settings.reachable().is_some()
    }

    fn reach(&mut self, on: bool) -> Result<(), String> {
        let (_, now) = peers::let_reach(&self.home, on)?;
        self.settings.peers = now.peers;
        self.reaches = peers::reaches();
        Ok(())
    }

    pub(super) fn choose_via(&mut self, route: Route, cx: &mut Context<Self>) {
        self.via = Some(route);
        if self.invite.is_some() {
            self.make_invite(cx);
        } else {
            cx.notify();
        }
    }

    fn set_reachable(&mut self, on: bool, cx: &mut Context<Self>) {
        self.flips = Some(self.flips.map_or(1, |flips| flips + 1));
        let kept = PcStore::new(&self.home).keep_reach_opened(None);
        match kept.and_then(|()| self.reach(on)) {
            Ok(()) => self.note = None,
            Err(error) => self.note = Some(Err(SharedString::from(error))),
        }
        cx.notify();
    }

    fn opens_to_browsers(&self) -> bool {
        self.settings.opens_to_browsers()
    }

    fn offers_web(&self) -> bool {
        self.opens_to_browsers() || (self.has_page)()
    }

    fn web_reach(&self) -> Option<&Reach> {
        if !self.opens_to_browsers() || self.web != Web::Open {
            return None;
        }
        let route = peers::picked(self.via, &self.reaches)?;
        self.reaches.iter().find(|reach| reach.route == route)
    }

    fn picks_guest(&self) -> bool {
        self.web_reach().is_some()
    }

    fn guest(&self) -> Guest {
        if !self.picks_guest() {
            return Guest::App;
        }
        self.guest.unwrap_or(if self.reachable() {
            Guest::App
        } else {
            Guest::Browser
        })
    }

    fn choose_guest(&mut self, guest: Guest, cx: &mut Context<Self>) {
        let was = self.guest();
        if was == guest {
            return;
        }
        let moved = self.guest_slid.map_or(1, |(_, moved)| moved + 1);
        self.guest_slid = Some((was as usize, moved));
        self.guest = Some(guest);
        self.revoke(cx);
        self.make_invite(cx);
    }

    fn set_browsers(&mut self, on: bool, cx: &mut Context<Self>) {
        self.web_flips = Some(self.web_flips.map_or(1, |flips| flips + 1));
        if self.invite.is_some() && self.guest() == Guest::Browser {
            self.revoke(cx);
        }
        match peers::let_browsers(&self.home, on) {
            Ok(now) => {
                self.settings.peers = now.peers;
                self.reaches = peers::reaches();
                self.note = None;
            }
            Err(error) => self.note = Some(Err(SharedString::from(error))),
        }
        cx.notify();
    }

    fn name_of(&self, key: &str) -> String {
        self.book.find(key).map_or_else(
            || shown_name("", key),
            |peer| shown_name(&peer.name, &peer.device),
        )
    }

    fn revoke(&mut self, cx: &mut Context<Self>) {
        PcStore::new(&self.home).close_invite();
        self.close_invite();
        cx.notify();
    }

    fn remove(&mut self, key: &str, cx: &mut Context<Self>) {
        let removed = PcStore::new(&self.home).edit_book(&mut |book| book.remove(key));
        if let Err(error) = removed {
            self.note = Some(Err(SharedString::from(error)));
        }
        self.reload(cx);
    }
}

impl Render for PcsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let words = &words().pcs;
        let invite = self.invite.is_none().then(|| {
            add_button(&theme, "invite", words.make_invite)
                .in_tab_order(&theme)
                .on_click(cx.listener(|view, _, _, cx| view.make_invite(cx)))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .child(form::titled(
                &theme,
                words.this_pc_section,
                None::<gpui::Div>,
                None::<gpui::Div>,
                self.this_pc(&theme, window, cx),
            ))
            .child(form::titled(
                &theme,
                words.linked_section,
                None::<gpui::Div>,
                invite,
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(self.new_device(&theme, window, cx))
                    .child(self.linked(&theme, cx)),
            ))
    }
}

mod cards;

#[cfg(test)]
#[path = "pcs.test.rs"]
mod tests;
