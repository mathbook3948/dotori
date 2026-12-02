//! The instructions card of the memory section: the rules the assistant keeps in every reply,
//! one per line, which the owner writes in one field. It is part of the settings view and saves
//! the way its fields do, when the owner leaves the field or closes the window. The main session
//! and other PCs change the instructions too, so the card reads them again whenever the settings
//! change.

use std::path::PathBuf;
use std::time::Duration;

use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use super::SettingsView;
use super::inline_field;
use crate::instructions;
use crate::instructions::MAX_LENGTH;
use crate::instructions::Refused;
use crate::settings;
use crate::settings::Settings;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::window::tokens::FIELD_TALL;
use crate::words::words;

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Why the last change did not go through.
pub(super) struct Refusal {
    pub(super) words: SharedString,
}

/// What the instructions card holds.
pub(super) struct Instructions {
    pub(super) shown: String,
    seen: Option<i64>,
    pub(super) field: Entity<TextInput>,
    pub(super) refused: Option<Refusal>,
    _reread: Task<()>,
}

impl Instructions {
    pub(super) fn of(settings: &Settings, path: PathBuf, cx: &mut Context<SettingsView>) -> Self {
        let shown = settings.instructions.clone();
        let field = cx.new(|cx| {
            let mut field = TextInput::multiline(words().settings.instruction_example, cx);
            field.set_text(&shown, cx);
            field
        });
        let reread = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let looked = {
                    let path = path.clone();
                    cx.background_executor()
                        .spawn(async move { settings::changes(&path) })
                        .await
                };
                let Ok(seen) = view.update(cx, |view, _| view.instructions.seen) else {
                    return;
                };
                if looked.is_none() || looked == seen {
                    continue;
                }
                let read = {
                    let path = path.clone();
                    cx.background_executor()
                        .spawn(async move { instructions::read(&path) })
                        .await
                };
                let took = view.update(cx, |view, cx| {
                    view.instructions.seen = looked;
                    if let Ok(block) = read
                        && block != view.instructions.shown
                    {
                        let typed = view.instructions.field.read(cx).text().to_owned();
                        let was = view.instructions.shown.clone();
                        view.instructions.shown = block;
                        if typed == was {
                            let kept = view.instructions.shown.clone();
                            view.instructions
                                .field
                                .update(cx, |field, cx| field.set_text(&kept, cx));
                            view.instructions.refused = None;
                        }
                        cx.notify();
                    }
                });
                if took.is_err() {
                    return;
                }
            }
        });
        Self {
            shown,
            seen: None,
            field,
            refused: None,
            _reread: reread,
        }
    }
}

fn refusal_words(refused: &Refused) -> SharedString {
    let said = &words().settings;
    match refused {
        Refused::TooLong => (said.instruction_too_long)(MAX_LENGTH).into(),
        Refused::Unsaved(error) => SharedString::from(error.clone()),
        Refused::Empty | Refused::NotFound | Refused::Ambiguous => SharedString::default(),
    }
}

impl SettingsView {
    /// Keeps the instructions the field reads, or keeps the field and says why not.
    pub(super) fn save_instructions(&mut self, cx: &mut Context<Self>) {
        let typed = self.instructions.field.read(cx).text().to_owned();
        if typed == self.instructions.shown {
            self.instructions.refused = None;
            return;
        }
        let path = self.home.settings();
        match instructions::save(&path, &typed) {
            Ok(kept) => {
                self.instructions.shown = kept.clone();
                self.instructions.refused = None;
                if typed != kept {
                    self.instructions
                        .field
                        .update(cx, |field, cx| field.set_text(&kept, cx));
                }
            }
            Err(refused) => {
                self.instructions.refused = Some(Refusal {
                    words: refusal_words(&refused),
                });
            }
        }
        cx.notify();
    }

    pub(super) fn instructions_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().settings;
        let state = &self.instructions;
        let field = inline_field(
            theme,
            window,
            cx,
            &state.field,
            state.refused.is_some(),
            Some(px(FIELD_TALL)),
        )
        .on_action(cx.listener(|view, _: &Submit, window, cx| {
            view.instructions
                .field
                .update(cx, |field, cx| field.line_break(window, cx));
        }));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(said.instructions_title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(prose(&(said.instructions_about)())),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| String::from("instruction-field"))
                    .child(field),
            )
            .children(state.refused.as_ref().map(|refused| {
                div()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(prose(&refused.words))
            }))
    }
}
