//! Keeping the conversation scrolled to the newest line while the owner reads at the bottom, the
//! way back down once they scrolled up, and the glide to a line a reply quotes.

use std::time::Instant;

use dotori_link::window::ToWindow;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::FontWeight;
use gpui::ListState;
use gpui::MouseButton;
use gpui::Pixels;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use super::BOTTOM_SLACK;
use super::ChatView;
use super::Follow;
use super::HEAD;
use super::Jump;
use super::LinkState;
use super::SEND_SIDE;
use super::entering;
use crate::window::focus::TabStopExt;
use crate::window::icons::ARROW_DOWN_ICON;
use crate::window::motion::FOLLOW;
use crate::window::motion::Fold;
use crate::window::motion::GLIDE;
use crate::window::motion::now;
use crate::window::parts::ICON_BUTTON_ICON;
use crate::window::parts::tip;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

impl ChatView {
    pub(super) fn at_bottom(&self) -> bool {
        let end = self.scroll.max_offset().height;
        -self.scroll.offset().y >= end - px(BOTTOM_SLACK)
    }

    pub(super) fn shows_to_latest(&self) -> bool {
        self.earlier.is_some()
            || self.scroll.laid_out() && self.follow == Follow::Off && !self.at_bottom()
    }

    /// How far the round button down to the latest line shows at `now`, from 0 to 1, or nothing
    /// once it faded out. It fades in when the owner scrolls up and out when they are back down,
    /// with `motion.expand`, turning back from where it is if they change their mind halfway.
    pub(super) fn fade_to_latest(&mut self, window: &mut Window, now: Instant) -> Option<f32> {
        let wanted = self.shows_to_latest();
        match &mut self.latest_fade {
            Some(fold) if fold.opens() != wanted => fold.turn(wanted, now),
            Some(_) => {}
            None if wanted => self.latest_fade = Some(Fold::opening(now)),
            None => return None,
        }
        let fold = self.latest_fade?;
        if fold.shut(now) {
            self.latest_fade = None;
            return None;
        }
        if fold.moving(now) {
            fold.seen(now);
            window.request_animation_frame();
        }
        Some(fold.shown_at(now))
    }

    pub(super) fn to_latest(
        &self,
        theme: &Theme,
        shown: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let opens = self.latest_fade.is_some_and(|fold| fold.opens());
        let button = entering(div(), shown)
            .id("to-latest")
            .debug_selector(|| String::from("to-latest"))
            .flex()
            .items_center()
            .justify_center()
            .size(px(SEND_SIDE))
            .rounded_full()
            .card(theme)
            .child(
                svg()
                    .path(ARROW_DOWN_ICON)
                    .size(px(ICON_BUTTON_ICON))
                    .text_color(theme.text),
            );
        if opens {
            button
                .cursor_pointer()
                .hover(|button| button.bg(theme.bubble))
                .tooltip(tip(vec![SharedString::new_static(words().chat.to_latest)]))
                .in_tab_order(theme)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                    view.go_to_latest(cx);
                }))
        } else {
            button
        }
    }

    /// The lines whose cards wait for the owner out of sight, as the last frame laid them out.
    pub(super) fn waiting_out_of_sight(&self) -> Vec<usize> {
        if self.earlier.is_some() || !self.scroll.laid_out() {
            return Vec::new();
        }
        self.waiting_cards()
            .filter(|n| {
                self.scroll
                    .out_of_sight(*n, px(HEAD), self.follow == Follow::Off)
            })
            .collect()
    }

    fn words_ahead_of(&self, n: usize) -> usize {
        let Some(topic) = topic_of(&self.lines[n]) else {
            return n;
        };
        let words = self.lines[..n]
            .iter()
            .rev()
            .take_while(|line| {
                topic_of(line) == Some(topic)
                    && matches!(
                        line.itself(),
                        ToWindow::Reply { .. } | ToWindow::Traffic { .. }
                    )
            })
            .count();
        n - words
    }

    /// The button to the first of the cards `hidden` out of sight, with how many there are, or
    /// nothing when there are none.
    pub(super) fn to_waiting(
        &self,
        theme: &Theme,
        hidden: &[usize],
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let first = self.words_ahead_of(*hidden.first()?);
        Some(
            div()
                .id("to-waiting")
                .debug_selector(|| String::from("to-waiting"))
                .flex()
                .items_center()
                .h(px(SEND_SIDE))
                .px_4()
                .rounded_full()
                .card(theme)
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|button| button.bg(theme.bubble))
                .child((words().chat.waiting_cards)(hidden.len()))
                .in_tab_order(theme)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.go_to_line(first, cx);
                    cx.notify();
                })),
        )
    }

    fn go_to_latest(&mut self, cx: &mut Context<Self>) {
        if self.earlier.is_some() {
            self.leave_earlier(cx);
        } else {
            self.go_down(now(cx));
        }
        cx.notify();
    }

    pub(super) fn go_down(&mut self, now: Instant) {
        self.wheel.stop();
        self.jump = None;
        self.follow = Follow::Going {
            began: now,
            done: 0.0,
        };
    }

    pub(super) fn step_follow(&mut self, now: Instant, cx: &App) -> bool {
        if self.earlier.is_some() {
            return false;
        }
        if self.wheel.held() {
            self.follow = Follow::Off;
        }
        match self.follow {
            Follow::Off => {
                self.scroll.stay();
                if self.scroll.laid_out()
                    && !self.wheel.gliding()
                    && self.jump.is_none()
                    && !self.long_open.moving(cx)
                    && self.below() <= px(0.5)
                {
                    self.follow = Follow::Kept;
                }
                false
            }
            Follow::Kept => {
                self.scroll.scroll_to_bottom();
                false
            }
            Follow::Going { began, done } => {
                let elapsed = now.saturating_duration_since(began);
                if !FOLLOW.moving(elapsed) {
                    self.follow = Follow::Kept;
                    self.scroll.scroll_to_bottom();
                    return true;
                }
                let at = FOLLOW.at(elapsed);
                let left = (1.0 - at) / (1.0 - done).max(f32::EPSILON);
                self.scroll.scroll_by(self.below() * (1.0 - left));
                self.follow = Follow::Going { began, done: at };
                true
            }
        }
    }

    pub(super) fn below(&self) -> Pixels {
        self.scroll.max_offset().height + self.scroll.offset().y
    }

    #[cfg(test)]
    pub(super) fn working_top(&self) -> Option<Pixels> {
        working_top(&self.scroll.list())
    }

    pub(super) fn shows_working(&self) -> bool {
        self.busy
            && matches!(self.link, LinkState::Connected)
            && self.card.kind.is_none()
            && !self.waits_on_the_owner()
    }

    pub(super) fn step_jump(&mut self, now: Instant) -> bool {
        let Some(jump) = self.jump else {
            return false;
        };
        let elapsed = now.saturating_duration_since(jump.began);
        let moving = GLIDE.moving(elapsed);
        let to = if moving {
            jump.distance * GLIDE.at(elapsed)
        } else {
            jump.distance
        };
        self.feed().scroll_by(to - jump.gone);
        self.jump = moving.then_some(Jump { gone: to, ..jump });
        moving
    }
}

fn topic_of(line: &ToWindow) -> Option<&str> {
    match line {
        ToWindow::From { topic, .. } => Some(topic),
        _ => None,
    }
}

pub(super) fn working_top(list: &ListState) -> Option<Pixels> {
    let viewport = list.viewport_bounds();
    if viewport.size.height <= px(0.) {
        return None;
    }
    let last = list.item_count().checked_sub(1)?;
    let end = list.bounds_for_item(last)?;
    let top = end.top() - viewport.top();
    (top < viewport.size.height && end.bottom() > viewport.top()).then_some(top)
}
