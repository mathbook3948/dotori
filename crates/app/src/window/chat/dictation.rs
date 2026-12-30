//! Dictation in the composer. Pressing the microphone starts it, the words appear where the caret
//! is while the owner speaks, and pressing it again stops it. The words are never sent by
//! themselves. Typing stops it too, keeping the words, and Escape takes them back out.

use std::time::Duration;
use std::time::Instant;

use dotori_voice::Heard;
use dotori_voice::Listening;
use dotori_voice::Trouble;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::SharedString;
use gpui::Task;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use super::ChatView;
use super::SEND_SIDE;
use crate::window::focus::TabStopExt;
use crate::window::icons::MIC_ICON;
use crate::window::input::Dictated;
use crate::window::parts::spinner;
use crate::window::parts::tip;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

/// Dictation stops by itself after this long without sound.
pub(super) const QUIET_LIMIT: Duration = Duration::from_secs(60);
const LONGEST: Duration = Duration::from_secs(600);
const QUIET: f32 = 0.02;
const LOOK_EVERY: Duration = Duration::from_millis(50);
const FALLING: f32 = 0.8;
/// A failure said under the composer goes by itself after this long.
pub(super) const FAILURE_SHOWN: Duration = Duration::from_secs(8);
const BAR_WIDTH: f32 = 3.;
const BAR_SHORTEST: f32 = 4.;
const BAR_REACH: f32 = 12.;
const BAR_WEIGHTS: [f32; 3] = [0.6, 1., 0.6];

/// Where dictation is.
#[derive(Default)]
pub(super) enum Dictating {
    #[default]
    Off,
    On(Running),
    /// The microphone or the recognizer failed, said under the composer until the owner types,
    /// presses the microphone again, or a moment passes.
    Failed {
        words: &'static str,
        typed: SharedString,
        _fading: Task<()>,
    },
}

pub(super) struct Running {
    listening: Box<dyn Listening>,
    dictated: Dictated,
    written: SharedString,
    shown: f32,
    began: Instant,
    loud_at: Instant,
    stopped: bool,
    _looking: Task<()>,
    _hearing: Task<()>,
}

impl Dictating {
    /// What went wrong, while it is still said.
    pub(super) fn failure(&self) -> Option<&'static str> {
        match self {
            Self::Failed { words, .. } => Some(words),
            Self::Off | Self::On(_) => None,
        }
    }

    pub(super) fn on(&self) -> bool {
        matches!(self, Self::On(_))
    }
}

impl ChatView {
    /// The composer's microphone, drawn in place of the send button while there is nothing to
    /// send: a microphone, the owner's level while they speak, and a turning mark while the last
    /// words are heard.
    pub(super) fn microphone(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let button = div()
            .id("dictate")
            .debug_selector(|| String::from("dictate"))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .size(px(SEND_SIDE))
            .rounded_full()
            .cursor_pointer();
        let button =
            match &self.dictating {
                Dictating::On(running) if running.stopped => button.bg(theme.bubble).child(
                    spinner(theme, 16., SharedString::new_static("dictation-hearing")),
                ),
                Dictating::On(running) => {
                    let reach = (running.shown * 4.).min(1.).sqrt();
                    button
                        .main_button(theme)
                        .children(BAR_WEIGHTS.map(|weight| {
                            div()
                                .w(px(BAR_WIDTH))
                                .h(px(BAR_SHORTEST + BAR_REACH * reach * weight))
                                .rounded_full()
                                .bg(theme.canvas)
                        }))
                }
                Dictating::Off | Dictating::Failed { .. } => button
                    .bg(theme.bubble)
                    .hover(|button| button.opacity(0.9))
                    .tooltip(tip(vec![SharedString::new_static(words().chat.dictate)]))
                    .child(
                        gpui::svg()
                            .path(MIC_ICON)
                            .size(px(18.))
                            .text_color(theme.text),
                    ),
            };
        button
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                view.press_microphone(cx);
            }))
    }

    fn press_microphone(&mut self, cx: &mut Context<Self>) {
        if self.dictating.on() {
            self.stop_dictating(cx);
        } else {
            self.start_dictating(cx);
        }
    }

    /// The composer changed. Words the owner typed end dictation, which keeps what it wrote, and
    /// a failure said under the composer goes.
    pub(super) fn composer_changed(&mut self, cx: &mut Context<Self>) {
        let known = match &self.dictating {
            Dictating::Off => return,
            Dictating::On(running) => &running.written,
            Dictating::Failed { typed, .. } => typed,
        };
        if self.input.read(cx).text() != known.as_ref() {
            self.dictating = Dictating::Off;
            cx.notify();
        }
    }

    /// Stops listening. The last words are still written once they are heard. Whether dictation
    /// was running.
    pub(super) fn stop_dictating(&mut self, cx: &mut Context<Self>) -> bool {
        let Dictating::On(running) = &mut self.dictating else {
            return false;
        };
        if !running.stopped {
            running.stopped = true;
            running.listening.stop();
            cx.notify();
        }
        true
    }

    /// Ends dictation and takes what it wrote back out. Whether dictation was running.
    pub(super) fn cancel_dictating(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.dictating.on() {
            return false;
        }
        if let Dictating::On(running) = std::mem::take(&mut self.dictating) {
            self.input
                .update(cx, |input, cx| input.take_back(running.dictated, cx));
        }
        cx.notify();
        true
    }

    fn start_dictating(&mut self, cx: &mut Context<Self>) {
        let Some(ears) = &self.ears else {
            return;
        };
        let (listening, mut heard) = ears.listen(LONGEST);
        let hearing = cx.spawn(async move |view, cx| {
            loop {
                let heard = heard.recv().await.unwrap_or_else(|| {
                    Heard::Failed(Trouble::Recognizer(String::from("the recognizer stopped")))
                });
                let going = view.update(cx, |view, cx| view.heard(heard, cx));
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        });
        let looking = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let going = view.update(cx, |view, cx| view.look_at_dictation(cx));
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        });
        let now = now(cx);
        self.dictating = Dictating::On(Running {
            listening,
            dictated: Dictated::default(),
            written: SharedString::from(self.input.read(cx).text().to_owned()),
            shown: 0.,
            began: now,
            loud_at: now,
            stopped: false,
            _looking: looking,
            _hearing: hearing,
        });
        cx.notify();
    }

    fn look_at_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        let at = now(cx);
        let Dictating::On(running) = &mut self.dictating else {
            return false;
        };
        if running.stopped {
            return false;
        }
        let level = running.listening.level();
        running.shown = level.max(running.shown * FALLING);
        if level >= QUIET {
            running.loud_at = at;
        }
        if at - running.loud_at >= QUIET_LIMIT || at - running.began >= LONGEST {
            self.stop_dictating(cx);
        }
        cx.notify();
        true
    }

    fn heard(&mut self, heard: Heard, cx: &mut Context<Self>) -> bool {
        let Dictating::On(running) = &mut self.dictating else {
            return false;
        };
        let (text, going) = match heard {
            Heard::SoFar(text) => (text, true),
            Heard::Whole(text) => (text, false),
            Heard::Failed(trouble) => {
                self.failed(&trouble, cx);
                return false;
            }
        };
        running.written = self.input.update(cx, |input, cx| {
            input.put_dictated(&mut running.dictated, &text, cx);
            SharedString::from(input.text().to_owned())
        });
        if !going {
            self.dictating = Dictating::Off;
        }
        cx.notify();
        going
    }

    fn failed(&mut self, trouble: &Trouble, cx: &mut Context<Self>) {
        let chat = &words().chat;
        let (words, error) = match trouble {
            Trouble::Microphone(error) => (chat.microphone_failed, error),
            Trouble::Recognizer(error) => (chat.dictation_failed, error),
        };
        eprintln!("dotori: dictation failed: {error}");
        let fading = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(FAILURE_SHOWN).await;
            let _ = view.update(cx, |view, cx| {
                if matches!(view.dictating, Dictating::Failed { .. }) {
                    view.dictating = Dictating::Off;
                    cx.notify();
                }
            });
        });
        self.dictating = Dictating::Failed {
            words,
            typed: SharedString::from(self.input.read(cx).text().to_owned()),
            _fading: fading,
        };
        cx.notify();
    }
}

fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

#[cfg(test)]
#[path = "dictation.test.rs"]
mod tests;
