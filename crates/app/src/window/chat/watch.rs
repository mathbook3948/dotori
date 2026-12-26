//! Telling the daemon whether the owner can see the conversation, and bringing them to the card a
//! notification was about.

use dotori_link::window::FromWindow;
use dotori_link::window::Spot;
use dotori_link::window::ToWindow;
use gpui::Context;
use gpui::Window;

use super::ChatView;
use super::LinkState;
use super::Showing;
use crate::window::motion::now;

impl ChatView {
    pub(super) fn report_watch(&mut self, window: &Window) {
        if self.link != LinkState::Connected {
            return;
        }
        let watched = window.is_window_active() && self.showing == Showing::Chat;
        let state = (watched, self.topic.clone());
        if self.watched_sent.as_ref() != Some(&state) {
            self.watched_sent = Some(state);
            let _ = self.say.send(FromWindow::Watched {
                watched,
                topic: self.topic.clone(),
            });
        }
    }

    pub(super) fn reveal(&mut self, at: Spot, topic: Option<String>, cx: &mut Context<Self>) {
        self.drawer_behind = false;
        self.topic_remove = None;
        self.pending_found = None;
        if self.showing != Showing::Chat {
            self.back_to_chat(cx);
        }
        self.shut_drawer(cx);
        if self.topic != topic && matches!(self.link, LinkState::Connected) {
            self.topic = topic.clone();
            self.replying = None;
            self.watched_sent = None;
            self.pending_reveal = Some((topic.clone(), at));
            let _ = self.say.send(FromWindow::OpenTopic { topic });
            cx.notify();
            return;
        }
        self.pending_reveal = None;
        self.reveal_loaded(at, cx);
    }

    pub(super) fn reveal_loaded(&mut self, at: Spot, cx: &mut Context<Self>) {
        let card =
            match at {
                Spot::Ask { id } => self.lines.iter().position(
                    |line| matches!(line, ToWindow::Ask { id: shown, .. } if *shown == id),
                ),
                Spot::Form { id } => self.lines.iter().position(
                    |line| matches!(line, ToWindow::Form { id: shown, .. } if *shown == id),
                ),
                Spot::End => None,
            };
        match card {
            Some(n) => {
                self.scroll.hold(self.lines.len(), self.card.kind.is_some());
                self.go_to_line(n, cx);
            }
            None => {
                self.leave_earlier(cx);
                self.go_down(now(cx));
                cx.notify();
            }
        }
    }
}
