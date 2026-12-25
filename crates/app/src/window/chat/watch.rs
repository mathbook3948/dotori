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
        if self.watched_sent != Some(watched) {
            self.watched_sent = Some(watched);
            let _ = self.say.send(FromWindow::Watched {
                watched,
                topic: None,
            });
        }
    }

    pub(super) fn reveal(&mut self, at: Spot, cx: &mut Context<Self>) {
        if self.showing != Showing::Chat {
            self.back_to_chat(cx);
        }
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
            Some(n) => self.go_to_line(n, cx),
            None => {
                self.leave_earlier(cx);
                self.go_down(now(cx));
                cx.notify();
            }
        }
    }
}
