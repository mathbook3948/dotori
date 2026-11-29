//! The card that shows which model memory search finds meaning with, and lets the owner pick
//! between the model on this PC and an embedding API. It is part of the settings view and saves
//! the way the model card does.

use dotori_mcp::memory::LocalModel;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use super::FIELD_RADIUS;
use super::Secret;
use super::SettingsView;
use super::field;
use super::field_ringed;
use super::segment;
use crate::language;
use crate::settings::EMBEDDING_KEY;
use crate::settings::EmbeddingSettings;
use crate::settings::MemorySettings;
use crate::settings::Settings;
use crate::settings::local_model;
use crate::window::input::TextInput;
use crate::window::parts::CHIP_ICON;
use crate::window::theme::Theme;
use crate::words::words;

pub(super) const SEARCH: &str = "search";

const ADDRESS_EXAMPLE: &str = "https://api.openai.com/v1";
const MODEL_EXAMPLE: &str = "text-embedding-3-small";
const DIMENSIONS_EXAMPLE: &str = "1536";

/// Where memory search gets its meaning from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchBy {
    Local,
    Api,
}

/// What the search card holds. The API fields keep what was typed while the model on this PC is
/// chosen, so going back and forth loses nothing.
pub(super) struct Search {
    pub(super) by: SearchBy,
    pub(super) base_url: Entity<TextInput>,
    pub(super) model: Entity<TextInput>,
    pub(super) key: Entity<TextInput>,
    pub(super) key_env: Option<String>,
    pub(super) dimensions: Entity<TextInput>,
}

impl Search {
    pub(super) fn of<T: 'static>(settings: &Settings, cx: &mut Context<T>) -> Self {
        let chosen = settings
            .memory
            .as_ref()
            .and_then(|memory| memory.embeddings.as_ref());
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
                SearchBy::Api
            } else {
                SearchBy::Local
            },
            base_url: field(ADDRESS_EXAMPLE, chosen.map(|api| api.base_url.as_str()), cx),
            model: field(MODEL_EXAMPLE, chosen.map(|api| api.model.as_str()), cx),
            key,
            key_env: chosen.and_then(|api| api.api_key_env.clone()),
            dimensions: field(
                DIMENSIONS_EXAMPLE,
                chosen
                    .and_then(|api| api.dimensions)
                    .map(|size| size.to_string())
                    .as_deref(),
                cx,
            ),
        }
    }
}

impl SettingsView {
    pub(super) fn search_key_name(&self) -> Option<String> {
        self.embedding.key_env.clone()
    }

    /// The model memory search runs on this PC, for the language dotori speaks.
    pub(super) fn local_search_model(&self) -> LocalModel {
        local_model(language::current())
    }

    fn typed_search(&self, input: &Entity<TextInput>, cx: &Context<Self>) -> String {
        input.read(cx).text().trim().to_owned()
    }

    /// Whether the API is chosen but its address or model is still missing, so nothing is saved.
    pub(super) fn search_unfinished(&self, cx: &Context<Self>) -> bool {
        self.embedding.by == SearchBy::Api
            && (self.typed_search(&self.embedding.base_url, cx).is_empty()
                || self.typed_search(&self.embedding.model, cx).is_empty())
    }

    /// The name the embedding key is kept under: the one the settings name, or else dotori's own
    /// once a key is typed.
    pub(super) fn search_key_to_save(&self, cx: &Context<Self>) -> Option<String> {
        match &self.embedding.key_env {
            Some(name) => Some(name.clone()),
            None => (!self.typed_search(&self.embedding.key, cx).is_empty())
                .then(|| EMBEDDING_KEY.to_owned()),
        }
    }

    /// The vector size typed for the API: `Ok(None)` when the field is empty, so the server
    /// chooses, and `Err` when it is not a whole number of at least 1.
    pub(super) fn typed_dimensions(&self, cx: &Context<Self>) -> Result<Option<u32>, ()> {
        let typed = self.typed_search(&self.embedding.dimensions, cx);
        if typed.is_empty() {
            return Ok(None);
        }
        typed
            .parse::<u32>()
            .ok()
            .filter(|size| *size >= 1)
            .map(Some)
            .ok_or(())
    }

    /// The `[memory]` table the card wants: none for the model on this PC.
    pub(super) fn memory_settings(&self, cx: &Context<Self>) -> Option<MemorySettings> {
        match self.embedding.by {
            SearchBy::Local => None,
            SearchBy::Api => Some(MemorySettings {
                embeddings: Some(EmbeddingSettings {
                    base_url: self.typed_search(&self.embedding.base_url, cx),
                    model: self.typed_search(&self.embedding.model, cx),
                    api_key_env: self.search_key_to_save(cx),
                    dimensions: self.typed_dimensions(cx).ok().flatten(),
                }),
            }),
        }
    }

    pub(super) fn typed_search_key(&self, parts: &[&str], cx: &Context<Self>) -> Option<Secret> {
        if !parts.contains(&"memory")
            || self.embedding.by != SearchBy::Api
            || self.search_unfinished(cx)
        {
            return None;
        }
        Some(Secret {
            input: self.embedding.key.clone(),
            name: self
                .search_key_to_save(cx)
                .unwrap_or_else(|| EMBEDDING_KEY.to_owned()),
            value: self.typed_search(&self.embedding.key, cx),
        })
    }

    pub(super) fn shown_search(&self, cx: &gpui::App) -> String {
        let text = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        format!(
            "{:?}\n{}\n{}\n{}\n{:?}\n{}",
            self.embedding.by,
            text(&self.embedding.base_url),
            text(&self.embedding.model),
            text(&self.embedding.key),
            self.embedding.key_env,
            text(&self.embedding.dimensions),
        )
    }

    fn choose_search(&mut self, by: SearchBy, cx: &mut Context<Self>) {
        if self.embedding.by == by {
            return;
        }
        self.slid(SEARCH, usize::from(self.embedding.by == SearchBy::Api));
        self.embedding.by = by;
        self.note = None;
        self.save_part("memory", true, cx);
        cx.notify();
    }

    pub(super) fn search_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().settings;
        let option =
            |id: &'static str, label: &'static str, by: SearchBy, cx: &mut Context<Self>| {
                segment(theme, id.to_owned(), label.into(), self.embedding.by == by)
                    .on_click(cx.listener(move |view, _, _, cx| view.choose_search(by, cx)))
            };
        let fields = div().flex().flex_col().gap_4();
        let fields = match self.embedding.by {
            SearchBy::Local => {
                let model = self.local_search_model();
                let title = model.title();
                let made_for = match model {
                    LocalModel::Korean => said.search_for_korean,
                    LocalModel::English => said.search_for_english,
                };
                fields.child(
                    div()
                        .debug_selector(move || format!("search-model-{title}"))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py_3()
                        .rounded(px(FIELD_RADIUS))
                        .bg(theme.canvas)
                        .child(
                            svg()
                                .path(CHIP_ICON)
                                .flex_none()
                                .size(px(17.))
                                .text_color(theme.muted),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                                .child(div().text_xs().text_color(theme.muted).child(made_for)),
                        ),
                )
            }
            SearchBy::Api => fields
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(said.search_api_about),
                )
                .child(field(
                    theme,
                    window,
                    cx,
                    said.base_url,
                    "",
                    &self.embedding.base_url,
                ))
                .child(field(
                    theme,
                    window,
                    cx,
                    said.model,
                    "",
                    &self.embedding.model,
                ))
                .child(self.secret_field(
                    theme,
                    window,
                    cx,
                    said.api_key,
                    &self.embedding.key,
                    self.search_key_name(),
                ))
                .child(field_ringed(
                    theme,
                    window,
                    cx,
                    said.dimensions,
                    said.dimensions_about,
                    &self.embedding.dimensions,
                    self.alarmed(&self.embedding.dimensions),
                ))
                .children(self.missing_line(theme, "memory")),
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(said.search_title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child((said.search_about)()),
                    ),
            )
            .child(self.track(
                theme,
                SEARCH,
                usize::from(self.embedding.by == SearchBy::Api),
                vec![
                    option("search-local", said.search_local, SearchBy::Local, cx),
                    option("search-api", said.openai_compatible, SearchBy::Api, cx),
                ],
            ))
            .child(fields)
    }
}
