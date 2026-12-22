//! The card that shows what writes down what the owner dictates, and lets the owner pick between
//! the speech model on this PC and a transcription API. It saves the way the search card does.

use dotori_secret::Secret;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

use super::SettingsView;
use super::Typed;
use super::fields::field;
use super::fields::segment;
use super::search::model_chip;
use crate::settings::DICTATION_KEY;
use crate::settings::DictationSettings;
use crate::settings::Settings;
use crate::settings::TranscriptionSettings;
use crate::settings::choices::LOCAL_DICTATION;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::theme::Theme;
use crate::words::words;

pub(super) const DICTATION: &str = "dictation";

const ADDRESS_EXAMPLE: &str = "https://api.openai.com/v1";
const MODEL_EXAMPLE: &str = "whisper-1";

/// What writes down what the owner says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeardBy {
    Local,
    Api,
}

/// What the dictation card holds. The API fields keep what was typed while the model on this PC
/// is chosen, so going back and forth loses nothing.
pub(super) struct Dictation {
    pub(super) by: HeardBy,
    pub(super) base_url: Entity<TextInput>,
    pub(super) model: Entity<TextInput>,
    pub(super) key: Entity<TextInput>,
}

impl Dictation {
    pub(super) fn of<T: 'static>(settings: &Settings, cx: &mut Context<T>) -> Self {
        let chosen = settings
            .dictation
            .as_ref()
            .and_then(|dictation| dictation.api.as_ref());
        let field = |placeholder: &'static str, text: Option<&str>, cx: &mut Context<T>| {
            cx.new(|cx| {
                let mut input = TextInput::new(placeholder, cx);
                if let Some(text) = text {
                    input.set_text(text, cx);
                }
                input
            })
        };
        let key = cx.new(|cx| TextInput::masked("", cx));
        cx.observe(&key, |_, _, cx| cx.notify()).detach();
        Self {
            by: if chosen.is_some() {
                HeardBy::Api
            } else {
                HeardBy::Local
            },
            base_url: field(ADDRESS_EXAMPLE, chosen.map(|api| api.base_url.as_str()), cx),
            model: field(MODEL_EXAMPLE, chosen.map(|api| api.model.as_str()), cx),
            key,
        }
    }
}

impl SettingsView {
    fn typed_dictation(&self, input: &Entity<TextInput>, cx: &Context<Self>) -> String {
        input.read(cx).text().trim().to_owned()
    }

    /// Whether the API is chosen but its address or model is still missing, so nothing is saved.
    pub(super) fn dictation_unfinished(&self, cx: &Context<Self>) -> bool {
        self.dictation.by == HeardBy::Api
            && (self
                .typed_dictation(&self.dictation.base_url, cx)
                .is_empty()
                || self.typed_dictation(&self.dictation.model, cx).is_empty())
    }

    /// The `[dictation]` table the card wants: none for the model on this PC.
    pub(super) fn dictation_settings(&self, cx: &Context<Self>) -> Option<DictationSettings> {
        match self.dictation.by {
            HeardBy::Local => None,
            HeardBy::Api => Some(DictationSettings {
                api: Some(TranscriptionSettings {
                    base_url: self.typed_dictation(&self.dictation.base_url, cx),
                    model: self.typed_dictation(&self.dictation.model, cx),
                }),
            }),
        }
    }

    pub(super) fn typed_dictation_key(&self, parts: &[&str], cx: &Context<Self>) -> Option<Typed> {
        if !parts.contains(&DICTATION)
            || self.dictation.by != HeardBy::Api
            || self.dictation_unfinished(cx)
        {
            return None;
        }
        Some(Typed {
            input: self.dictation.key.clone(),
            name: DICTATION_KEY.to_owned(),
            value: Secret::new(self.typed_dictation(&self.dictation.key, cx)),
        })
    }

    pub(super) fn shown_dictation(&self, cx: &gpui::App) -> String {
        let text = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        format!(
            "{:?}\n{}\n{}\n{}",
            self.dictation.by,
            text(&self.dictation.base_url),
            text(&self.dictation.model),
            text(&self.dictation.key),
        )
    }

    fn choose_dictation(&mut self, by: HeardBy, cx: &mut Context<Self>) {
        if self.dictation.by == by {
            return;
        }
        self.slid(DICTATION, usize::from(self.dictation.by == HeardBy::Api));
        self.dictation.by = by;
        self.note = None;
        self.save_part(DICTATION, true, cx);
        cx.notify();
    }

    pub(super) fn dictation_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().settings;
        let option =
            |id: &'static str, label: &'static str, by: HeardBy, cx: &mut Context<Self>| {
                (
                    label.into(),
                    segment(theme, id.to_owned(), label.into(), self.dictation.by == by)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| view.choose_dictation(by, cx))),
                )
            };
        let fields = div().flex().flex_col().gap_4();
        let fields = match self.dictation.by {
            HeardBy::Local => fields.child(form::row(
                theme,
                said.model,
                model_chip(theme, LOCAL_DICTATION, said.dictation_for),
                [],
            )),
            HeardBy::Api => fields
                .child(field(
                    theme,
                    window,
                    cx,
                    said.base_url,
                    [form::about(said.dictation_api_about)],
                    &self.dictation.base_url,
                ))
                .child(field(
                    theme,
                    window,
                    cx,
                    said.model,
                    [],
                    &self.dictation.model,
                ))
                .child(self.secret_field(theme, window, cx, said.api_key, &self.dictation.key))
                .children(self.missing_line(theme, DICTATION)),
        };
        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(form::row_beside(
                theme,
                said.search_by,
                self.track(
                    theme,
                    window,
                    DICTATION,
                    usize::from(self.dictation.by == HeardBy::Api),
                    vec![
                        option("dictation-local", said.search_local, HeardBy::Local, cx),
                        option("dictation-api", said.openai_compatible, HeardBy::Api, cx),
                    ],
                ),
                [],
            ))
            .child(fields);
        form::titled(
            theme,
            said.dictation_title,
            Some(said.dictation_about),
            None::<gpui::Div>,
            form::filled(theme, body),
        )
    }
}
