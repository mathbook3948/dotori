//! Joining a PC that already runs dotori instead of walking the steps: the code and address
//! fields, the join itself, and what went wrong.

use dotori_connectors::peer::hub::JoinError;
use dotori_link::Code;
use gpui::App;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::first_run;
use crate::first_run::FirstRun;
use crate::joining::Unjoinable;
use crate::joining::cleaned;
use crate::joining::join_target;
use crate::pc_store::PcStore;
use crate::window::input::TextInput;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::words;

use super::super::SettingsView;
use super::Ground;
use super::field;
use super::heading;
use super::label;

/// The screen behind the greeting's link, which joins this PC to one the owner already uses.
pub(in crate::window::settings) struct JoinScreen {
    pub(in crate::window::settings) code: Entity<TextInput>,
    pub(in crate::window::settings) address: Entity<TextInput>,
    /// Whether the address field shows, once the code names no address or none of its addresses
    /// answered.
    pub(in crate::window::settings) typing_address: bool,
    pub(in crate::window::settings) state: Joining,
    _work: Option<Task<()>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::window::settings) enum Joining {
    /// The owner types the code, with what went wrong last time.
    Typing(Option<Failure>),
    Waiting,
}

/// What went wrong joining, shown under the field it is about.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::window::settings) enum Failure {
    Typed(Unjoinable),
    /// The other PC was not reached or refused the code, or first run could not be kept.
    Joining(SharedString),
}

impl Failure {
    fn words(&self) -> SharedString {
        let words = &words().onboarding;
        match self {
            Failure::Typed(Unjoinable::UnreadableCode) => {
                SharedString::new_static(words.code_unreadable)
            }
            Failure::Typed(Unjoinable::NoAddress) => SharedString::new_static(words.address_needed),
            Failure::Joining(words) => words.clone(),
        }
    }
}

impl SettingsView {
    pub(super) fn open_join(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let words = &words().onboarding;
        let copied = copied_code(cx);
        let code = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            if let Some(copied) = &copied {
                input.set_text(copied, cx);
            }
            input
        });
        let address = cx.new(|cx| TextInput::new(words.address_placeholder, cx));
        cx.observe(&code, |_, _, cx| cx.notify()).detach();
        window.focus(&code.focus_handle(cx), cx);
        self.join = Some(JoinScreen {
            code,
            address,
            typing_address: false,
            state: Joining::Typing(None),
            _work: None,
        });
        self.moves += 1;
        self.slides.clear();
        self.forward = true;
        self.note = None;
        cx.notify();
    }

    pub(in crate::window::settings) fn leave_join(&mut self, cx: &mut gpui::Context<Self>) {
        if !matches!(
            self.join.as_ref().map(|join| &join.state),
            Some(Joining::Typing(_))
        ) {
            return;
        }
        self.join = None;
        self.moves += 1;
        self.slides.clear();
        self.forward = false;
        cx.notify();
    }

    pub(in crate::window::settings) fn join_advance(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(join) = self.join.as_mut() else {
            return;
        };
        match &join.state {
            Joining::Typing(_) => {}
            Joining::Waiting => return,
        }
        if join.code.read(cx).text().trim().is_empty() {
            match copied_code(cx) {
                Some(copied) => join
                    .code
                    .update(cx, |input, cx| input.set_text(&copied, cx)),
                None => {
                    join.state = Joining::Typing(Some(Failure::Joining(SharedString::new_static(
                        words().onboarding.nothing_to_paste,
                    ))));
                    cx.notify();
                    return;
                }
            }
        }
        let typed = (
            join.code.read(cx).text().to_owned(),
            join.address.read(cx).text().to_owned(),
        );
        let (code, addresses) = match join_target(&typed.0, &typed.1) {
            Ok(target) => target,
            Err(error) => {
                join.typing_address |= error == Unjoinable::NoAddress;
                join.state = Joining::Typing(Some(Failure::Typed(error)));
                cx.notify();
                return;
            }
        };
        let joined = (self.joiner)(&self.home, code, addresses);
        for input in [&join.code, &join.address] {
            input.update(cx, |input, cx| input.set_locked(true, cx));
        }
        join.state = Joining::Waiting;
        self.note = None;
        let home = self.home.clone();
        join._work = Some(cx.spawn_in(window, async move |view, cx| {
            let joined = joined.await.unwrap_or_else(|_| {
                Err(JoinError::Here(String::from(
                    words().onboarding.join_stopped,
                )))
            });
            let kept = match joined {
                Ok(_) => cx
                    .background_spawn(async move {
                        first_run::write(&PcStore::new(&home), FirstRun::Joined)
                    })
                    .await
                    .map_err(JoinError::Here),
                Err(error) => Err(error),
            };
            let Err(error) = kept else {
                let _ = view.update_in(cx, |view, window, cx| view.begin_chat(window, cx));
                return;
            };
            eprintln!("dotori: joining another PC failed: {error}");
            let there = matches!(error, JoinError::There(_));
            let failure = match error {
                JoinError::OtherVersion => {
                    SharedString::from(words().onboarding.join_other_version)
                }
                JoinError::There(_) => SharedString::from((words().onboarding.join_failed)()),
                JoinError::Here(error) => {
                    SharedString::from((words().onboarding.join_here_failed)(&error))
                }
            };
            let _ = view.update(cx, |view, cx| {
                if let Some(join) = view.join.as_mut() {
                    join.typing_address |= there;
                    join.state = Joining::Typing(Some(Failure::Joining(failure)));
                    for input in [&join.code, &join.address] {
                        input.update(cx, |input, cx| input.set_locked(false, cx));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn join_step(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let words = &words().onboarding;
        let Some(join) = &self.join else {
            return div();
        };
        let failed = match &join.state {
            Joining::Typing(Some(failure)) => Some(failure),
            _ => None,
        };
        let under = |about: bool| {
            failed.filter(|_| about).map(|failure| {
                div()
                    .mt_2()
                    .text_size(px(13.))
                    .text_color(theme.danger)
                    .child(prose(&failure.words()))
            })
        };
        let code_wrong = failed == Some(&Failure::Typed(Unjoinable::UnreadableCode));
        let address_wrong = failed == Some(&Failure::Typed(Unjoinable::NoAddress));
        div()
            .flex()
            .flex_col()
            .child(heading(words.join_title))
            .child(
                div()
                    .mb_4()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(theme.muted)
                    .child(prose(words.join_hint)),
            )
            .child(label(theme, words.code_label))
            .child(field(
                theme,
                window,
                cx,
                "join-code",
                &join.code,
                code_wrong,
                Ground::Canvas,
            ))
            .children(under(code_wrong || !join.typing_address))
            .when(join.typing_address, |screen| {
                screen
                    .child(div().h_3p5())
                    .child(label(theme, words.pc_address_label))
                    .child(field(
                        theme,
                        window,
                        cx,
                        "join-address",
                        &join.address,
                        address_wrong,
                        Ground::Canvas,
                    ))
                    .children(under(!code_wrong))
            })
    }
}

fn copied_code(cx: &App) -> Option<String> {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .map(|text| cleaned(&text))
        .filter(|text| Code::read(text).is_some())
}
