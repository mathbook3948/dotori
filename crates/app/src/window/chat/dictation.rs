//! Dictation in the composer. Holding the microphone button records until it is let go, and the
//! words go into the composer to send by hand. A short press records until the next press,
//! which sends the words once they are a few words long, so a stray press never sends a word.
//! Escape drops what is being recorded or heard.

use std::time::Duration;
use std::time::Instant;

use dotori_voice::Listening;
use dotori_voice::word_count;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Task;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use super::ChatView;
use super::SEND_SIDE;
use crate::window::focus::TabStopExt;
use crate::window::icons::MIC_ICON;
use crate::window::parts::spinner;
use crate::window::parts::tip;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

/// A press held this long records only while held.
pub(super) const HELD: Duration = Duration::from_millis(300);
/// A recording from one press to the next stops by itself after this long without sound.
pub(super) const QUIET_LIMIT: Duration = Duration::from_secs(60);
/// No recording runs longer than this.
pub(super) const LONGEST: Duration = Duration::from_secs(600);
const SHORTEST_SECONDS: f32 = 0.3;
/// A press to stop sends the words when they are at least this many.
pub(super) const SENT_FROM: usize = 3;
const QUIET: f32 = 0.02;
const LOOK_EVERY: Duration = Duration::from_millis(50);
const FALLING: f32 = 0.8;
const TAIL: Duration = Duration::from_millis(250);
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
    Listening(Recording),
    /// What was recorded is being heard. `sends` once it was stopped by a second press.
    Hearing {
        sends: bool,
        _heard: Task<()>,
    },
    /// The microphone or the recognizer failed, said under the composer until the owner types,
    /// presses the microphone again, or a moment passes.
    Failed {
        words: &'static str,
        typed: SharedString,
        _fading: Task<()>,
    },
}

pub(super) struct Recording {
    listening: Box<dyn Listening>,
    shown: f32,
    began: Instant,
    loud_at: Instant,
    pressed: Option<Instant>,
    tapped: bool,
    stopping: Option<(Instant, bool)>,
    _looking: Task<()>,
}

impl Dictating {
    /// How loud the owner is now, from 0 to 1, while recording.
    pub(super) fn level(&self) -> Option<f32> {
        match self {
            Self::Listening(recording) => Some(recording.shown),
            Self::Off | Self::Hearing { .. } | Self::Failed { .. } => None,
        }
    }

    /// What went wrong, while it is still said.
    pub(super) fn failure(&self) -> Option<&'static str> {
        match self {
            Self::Failed { words, .. } => Some(words),
            Self::Off | Self::Listening(_) | Self::Hearing { .. } => None,
        }
    }

    pub(super) fn hearing(&self) -> bool {
        matches!(self, Self::Hearing { .. })
    }

    pub(super) fn on(&self) -> bool {
        matches!(self, Self::Listening(_) | Self::Hearing { .. })
    }
}

impl ChatView {
    /// The composer's microphone, drawn in place of the send button while there is nothing to
    /// send: a microphone, the owner's level while recording, and a turning mark while what they
    /// said is heard.
    pub(super) fn microphone(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let level = self.dictating.level();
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
        let button = match level {
            Some(level) => {
                let reach = (level * 4.).min(1.).sqrt();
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
            None if self.dictating.hearing() => button.bg(theme.bubble).child(spinner(
                theme,
                16.,
                SharedString::new_static("dictation-hearing"),
            )),
            None => button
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    cx.stop_propagation();
                    view.press_microphone(cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| view.release_microphone(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| view.release_microphone(cx)),
            )
            .on_click(cx.listener(|view, event: &ClickEvent, _, cx| {
                if event.is_keyboard() {
                    view.press_microphone(cx);
                    view.release_microphone(cx);
                }
            }))
    }

    /// The owner pressed the microphone button: recording starts, or a recording started by a
    /// short press stops and is sent.
    pub(super) fn press_microphone(&mut self, cx: &mut Context<Self>) {
        match &mut self.dictating {
            Dictating::Off | Dictating::Failed { .. } => self.start_dictating(cx),
            Dictating::Listening(recording) if recording.tapped && recording.stopping.is_none() => {
                self.stop_dictating(true, cx);
                cx.notify();
            }
            Dictating::Listening(_) | Dictating::Hearing { .. } => {}
        }
    }

    /// The composer changed: a failure said under it goes once the owner types.
    pub(super) fn composer_changed(&mut self, cx: &mut Context<Self>) {
        let Dictating::Failed { typed, .. } = &self.dictating else {
            return;
        };
        if self.input.read(cx).text() != typed.as_ref() {
            self.dictating = Dictating::Off;
            cx.notify();
        }
    }

    /// The owner let the microphone button go: a held press stops recording, and a short one
    /// keeps it going until the next press.
    pub(super) fn release_microphone(&mut self, cx: &mut Context<Self>) {
        let Dictating::Listening(recording) = &mut self.dictating else {
            return;
        };
        let Some(pressed) = recording.pressed.take() else {
            return;
        };
        if now(cx) - pressed >= HELD {
            self.stop_dictating(false, cx);
        } else {
            recording.tapped = true;
        }
        cx.notify();
    }

    /// Drops what is being recorded or heard. Whether anything was dropped.
    pub(super) fn cancel_dictating(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.dictating.on() {
            return false;
        }
        self.dictating = Dictating::Off;
        cx.notify();
        true
    }

    fn start_dictating(&mut self, cx: &mut Context<Self>) {
        let Some(ears) = &self.ears else {
            return;
        };
        let listening = match ears.listen(LONGEST + TAIL * 2) {
            Ok(listening) => listening,
            Err(error) => {
                self.failed(Failed::Microphone, &error, cx);
                return;
            }
        };
        let now = now(cx);
        let looking = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let going = view.update(cx, |view, cx| view.look_at_recording(cx));
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        });
        self.dictating = Dictating::Listening(Recording {
            listening,
            shown: 0.,
            began: now,
            loud_at: now,
            pressed: Some(now),
            tapped: false,
            stopping: None,
            _looking: looking,
        });
        cx.notify();
    }

    fn look_at_recording(&mut self, cx: &mut Context<Self>) -> bool {
        let Dictating::Listening(recording) = &mut self.dictating else {
            return false;
        };
        if let Some(error) = recording.listening.failure() {
            self.failed(Failed::Microphone, &error, cx);
            return false;
        }
        let level = recording.listening.level();
        let at = now(cx);
        recording.shown = level.max(recording.shown * FALLING);
        if level >= QUIET {
            recording.loud_at = at;
        }
        if let Some((stopped, sends)) = recording.stopping {
            if at - stopped >= TAIL {
                self.hear_recording(sends, cx);
                return false;
            }
        } else if recording.tapped && at - recording.loud_at >= QUIET_LIMIT
            || at - recording.began >= LONGEST
        {
            self.stop_dictating(false, cx);
        }
        cx.notify();
        true
    }

    fn stop_dictating(&mut self, sends: bool, cx: &App) {
        let at = now(cx);
        if let Dictating::Listening(recording) = &mut self.dictating
            && recording.stopping.is_none()
        {
            recording.stopping = Some((at, sends));
        }
    }

    fn hear_recording(&mut self, sends: bool, cx: &mut Context<Self>) {
        let (Dictating::Listening(recording), Some(ears)) =
            (std::mem::take(&mut self.dictating), &self.ears)
        else {
            return;
        };
        let sound = recording.listening.finish();
        if sound.seconds() < SHORTEST_SECONDS {
            cx.notify();
            return;
        }
        let heard = ears.hear(sound);
        let task = cx.spawn(async move |view, cx| {
            let heard = heard
                .await
                .unwrap_or_else(|_| Err(String::from("the recognizer stopped")));
            let _ = view.update(cx, |view, cx| view.heard(heard, cx));
        });
        self.dictating = Dictating::Hearing {
            sends,
            _heard: task,
        };
        cx.notify();
    }

    fn heard(&mut self, heard: Result<String, String>, cx: &mut Context<Self>) {
        let Dictating::Hearing { sends, .. } = std::mem::take(&mut self.dictating) else {
            return;
        };
        match heard {
            Ok(text) => {
                let text = text.trim().to_owned();
                self.input
                    .update(cx, |input, cx| input.put_dictated(&text, cx));
                if sends && word_count(&text) >= SENT_FROM {
                    self.send(cx);
                }
            }
            Err(error) => self.failed(Failed::Hearing, &error, cx),
        }
        cx.notify();
    }

    fn failed(&mut self, failed: Failed, error: &str, cx: &mut Context<Self>) {
        eprintln!("dotori: dictation failed: {error}");
        let chat = &words().chat;
        let words = match failed {
            Failed::Microphone => chat.microphone_failed,
            Failed::Hearing => chat.dictation_failed,
        };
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

enum Failed {
    Microphone,
    Hearing,
}
