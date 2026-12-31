//! The settings window's card for the owner's other PCs: an invite code to hand out and the PCs
//! linked so far. A PC joins only from the greeting, so two PCs already in use never merge their
//! memos by accident.

use std::time::Duration;

use gpui::App;
use gpui::Context;
use gpui::Entity;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::home::Home;
use crate::peers;
use crate::peers::Route;
use crate::settings::Settings;
use crate::settings::devices::Devices;
use crate::settings::devices::Guest;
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

const REFRESH: Duration = Duration::from_secs(2);

pub(crate) struct PcsView {
    pub(super) devices: Devices,
    pub(super) name: Entity<TextInput>,
    guest_slid: Option<(usize, usize)>,
    flips: Option<usize>,
    web_flips: Option<usize>,
    copied: Copied,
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
        Self {
            devices: Devices::new(home, settings),
            name,
            guest_slid: None,
            flips: None,
            web_flips: None,
            copied: Copied::default(),
            ask: None,
            _refresh: refresh,
        }
    }

    #[cfg(test)]
    pub(super) fn shown_code(&self) -> Option<String> {
        self.devices
            .invite
            .as_ref()
            .map(|(code, _)| code.expose().clone())
    }

    /// The name typed for this PC, or nothing when the field is empty.
    pub(crate) fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).text().trim().to_owned()
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.devices.reload();
        cx.notify();
    }

    fn invited(&mut self, code: Option<String>, cx: &mut Context<Self>) {
        if let Some(code) = code {
            Copied::copy(
                self,
                |view| &mut view.copied,
                format!("{INVITE}-copy"),
                code,
                cx,
            );
        }
        cx.notify();
    }

    fn make_invite(&mut self, cx: &mut Context<Self>) {
        let code = self.devices.make_invite();
        self.invited(code, cx);
    }

    pub(super) fn choose_via(&mut self, route: Route, cx: &mut Context<Self>) {
        let code = self.devices.choose_via(route);
        self.invited(code, cx);
    }

    fn set_reachable(&mut self, on: bool, cx: &mut Context<Self>) {
        self.flips = Some(self.flips.map_or(1, |flips| flips + 1));
        self.devices.set_reachable(on);
        cx.notify();
    }

    fn choose_guest(&mut self, guest: Guest, cx: &mut Context<Self>) {
        let was = self.devices.guest();
        if was == guest {
            return;
        }
        let moved = self.guest_slid.map_or(1, |(_, moved)| moved + 1);
        self.guest_slid = Some((was as usize, moved));
        let code = self.devices.choose_guest(guest);
        self.invited(code, cx);
    }

    fn set_browsers(&mut self, on: bool, cx: &mut Context<Self>) {
        self.web_flips = Some(self.web_flips.map_or(1, |flips| flips + 1));
        self.devices.set_browsers(on);
        cx.notify();
    }

    fn revoke(&mut self, cx: &mut Context<Self>) {
        self.devices.revoke();
        cx.notify();
    }

    fn remove(&mut self, key: &str, cx: &mut Context<Self>) {
        self.devices.remove(key);
        cx.notify();
    }
}

impl Render for PcsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let words = &words().pcs;
        let invite = self.devices.invite.is_none().then(|| {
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
