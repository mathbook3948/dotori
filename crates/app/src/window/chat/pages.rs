//! The pages the chat window turns to: settings, kept pages, the side card and the drawer.

use std::time::Instant;

use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::MouseButton;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

use crate::settings::Settings;
use crate::window::focus::TabStopExt;
use crate::window::icons::SETTINGS_ICON;
use crate::window::kept::KeptView;
use crate::window::kept::OpenSettings;
use crate::window::kept::Opening;
use crate::window::motion::Fold;
use crate::window::parts::icon_button;
use crate::window::settings::BackToChat;
use crate::window::settings::Part;
use crate::window::settings::SettingsView;
use crate::window::theme::Theme;
use crate::words::words;

use super::ChatView;
use super::GLANCE_EVERY;
use super::LinkState;
use super::Showing;
use crate::window::motion::now;

impl ChatView {
    pub(super) fn show_side(&mut self, shown: bool, cx: &mut Context<Self>) {
        if shown == self.glancing.is_some() {
            return;
        }
        let keeper = self.keeper.clone().filter(|_| shown);
        self.glancing = keeper.map(|keeper| {
            cx.spawn(async move |view, cx| {
                loop {
                    let keeper = keeper.clone();
                    let read = cx.background_spawn(async move { keeper.read() }).await;
                    let kept = view.update(cx, |view, cx| {
                        if view.held != read {
                            view.held = read;
                            cx.notify();
                        }
                    });
                    if kept.is_err() {
                        return;
                    }
                    cx.background_executor().timer(GLANCE_EVERY).await;
                }
            })
        });
    }

    /// Shows the settings in this window, at `part` when one is named.
    pub(crate) fn open_settings(
        &mut self,
        part: Option<Part>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.showing != Showing::Settings {
            self.settings = None;
        }
        if self.settings.is_none() {
            let Some(home) = self.home.clone() else {
                return;
            };
            let settings = match Settings::load(&home.settings()) {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!("dotori: the settings cannot be read: {error}");
                    return;
                }
            };
            let view = cx.new(|cx| SettingsView::new(home, settings, window, cx));
            cx.subscribe(&view, |chat, _, _: &BackToChat, cx| chat.back_to_chat(cx))
                .detach();
            self.settings = Some(view);
        }
        if let (Some(settings), Some(part)) = (&self.settings, part) {
            settings.update(cx, |settings, cx| settings.go_to(part, cx));
        }
        self.turn_to(Showing::Settings, cx);
    }

    /// Shows the memory, the routines or the skills in this window, at what `opening` names.
    pub(crate) fn open_kept(
        &mut self,
        opening: impl Into<Opening>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opening = opening.into();
        match &self.kept {
            Some(kept) => kept.update(cx, |kept, cx| kept.open(opening, cx)),
            None => {
                let Some(home) = self.home.clone() else {
                    return;
                };
                let say = self.say.clone();
                let view = cx.new(|cx| KeptView::new(home, say, opening, cx));
                cx.subscribe(&view, |chat, _, _: &BackToChat, cx| chat.back_to_chat(cx))
                    .detach();
                cx.subscribe_in(
                    &view,
                    window,
                    |chat, _, event: &OpenSettings, window, cx| {
                        chat.open_settings(Some(event.0), window, cx)
                    },
                )
                .detach();
                self.kept = Some(view);
            }
        }
        self.turn_to(Showing::Kept, cx);
    }

    pub(super) fn page(&self) -> Option<Div> {
        let settings = self
            .settings
            .clone()
            .filter(|_| self.showing == Showing::Settings)?;
        Some(div().flex_1().min_h_0().child(settings))
    }

    pub(super) fn kept_card(&self) -> Option<Div> {
        let kept = self
            .kept
            .clone()
            .filter(|_| self.showing == Showing::Kept)?;
        Some(div().absolute().inset_0().child(kept))
    }

    pub(super) fn back_to_chat(&mut self, cx: &mut Context<Self>) {
        self.turn_to(Showing::Chat, cx);
        if std::mem::take(&mut self.drawer_behind) {
            self.drawer = Some(Fold::open(now(cx)));
            self.focus_drawer = true;
        } else {
            self.focus_composer = true;
        }
    }

    pub(super) fn turn_to(&mut self, showing: Showing, cx: &mut Context<Self>) {
        if self.showing == Showing::Settings && showing != Showing::Settings {
            self.keep_settings(cx);
        }
        if self.showing == Showing::Chat && showing != Showing::Chat {
            self.drawer_behind =
                showing.returns_to_drawer() && self.drawer.is_some_and(|drawer| drawer.opens());
        }
        self.showing = showing;
        if showing != Showing::Chat {
            self.drawer = None;
            self.hovered_topic = None;
            self.reset_topic_adding(cx);
        }
        if let Some(kept) = &self.kept {
            kept.update(cx, |kept, cx| {
                kept.set_visible(showing == Showing::Kept, cx)
            });
        }
        cx.notify();
    }

    pub(super) fn keep_settings(&self, cx: &mut App) {
        if let Some(settings) = &self.settings {
            settings.update(cx, |settings, cx| settings.save_all(cx));
        }
    }

    pub(super) fn shows_buttons(&self) -> bool {
        !matches!(self.link, LinkState::Opening | LinkState::Starting)
            || self.showing != Showing::Chat
    }

    pub(super) fn settings_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        div().when(self.showing == Showing::Chat, |strip| {
            strip.child(
                icon_button("settings", SETTINGS_ICON, words().common.settings, theme)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .in_tab_order(theme)
                    .on_click(
                        cx.listener(|view, _, window, cx| view.open_settings(None, window, cx)),
                    ),
            )
        })
    }

    /// Opens the drawer from where it is now.
    pub(crate) fn open_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hovered_topic = None;
        let now = now(cx);
        match &mut self.drawer {
            Some(drawer) => drawer.turn(true, now),
            None => self.drawer = Some(Fold::opening(now)),
        }
        window.focus(&self.drawer_focus, cx);
        cx.notify();
    }

    /// Closes the drawer from where it is now and gives the composer its focus back.
    pub(crate) fn shut_drawer(&mut self, cx: &mut Context<Self>) {
        self.hovered_topic = None;
        self.topic_drag = None;
        if let Some(drawer) = &mut self.drawer {
            drawer.turn(false, now(cx));
            self.focus_composer = true;
            cx.notify();
        }
    }

    pub(super) fn drawer_shown(&mut self, window: &mut Window, now: Instant) -> Option<f32> {
        let drawer = self.drawer?;
        if drawer.shut(now) {
            self.drawer = None;
            return None;
        }
        if drawer.moving(now) {
            drawer.seen(now);
            window.request_animation_frame();
        }
        Some(drawer.shown_at(now))
    }
}
