//! The wardrobe under the assistant's character, where the owner first picks a finished character
//! and then changes its kind, its paints and its pattern one at a time. Rows that change the whole
//! character come first, then the rows of each part in the order the parts stand on the character,
//! top before body. Every choice is drawn as what it makes, so no row needs words beyond its name,
//! and each one takes effect as it is pressed.

use gpui::Context;
use gpui::Div;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;

use super::SettingsView;
use super::form;
use crate::character::Character;
use crate::character::Kind;
use crate::character::PRESETS;
use crate::character::Paint;
use crate::character::Texture;
use crate::window::figure::paint;
use crate::window::focus::TabStopExt;
use crate::window::identity;
use crate::window::parts::standing;
use crate::window::spaced;
use crate::window::spaced::Spaced;
use crate::window::theme::Theme;
use crate::window::tokens::DOT;
use crate::window::tokens::MD_RADIUS;
use crate::window::tokens::RING;
use crate::window::tokens::SWATCH;
use crate::words::words;
use gpui::px;

const GAP: f32 = 4.;
const TILE: f32 = SWATCH + 6. * RING;
const PRESETS_IN_A_ROW: f32 = 5.;

impl SettingsView {
    /// The wardrobe as rows of the settings' identity card.
    pub(super) fn wardrobe_rows(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        div().flex().flex_col().gap_4().children(
            self.wardrobe_lines(theme, cx)
                .into_iter()
                .map(|(label, choices)| form::row(theme, label, choices, [])),
        )
    }

    /// The wardrobe as the onboarding window shows it, each row's name above its choices.
    pub(super) fn wardrobe(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(
                self.wardrobe_lines(theme, cx)
                    .into_iter()
                    .map(|(label, choices)| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(div().text_xs().text_color(theme.muted).child(label))
                            .child(choices)
                    }),
            )
    }

    fn wardrobe_lines(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<(&'static str, Spaced)> {
        let worn = identity::character();
        let said = &words().settings;
        let line = |choices: Vec<Div>| {
            spaced::wrapping()
                .gap(px(GAP))
                .children(choices.into_iter().map(|choice| choice.flex_none()))
        };
        let presets: Vec<Div> = PRESETS
            .into_iter()
            .enumerate()
            .map(|(at, preset)| self.choice(theme, format!("preset-{at}"), preset, cx))
            .collect();
        let kinds = Kind::ALL
            .into_iter()
            .map(|kind| {
                let id = format!("kind-{}", kind.name());
                self.choice(theme, id, Character { kind, ..worn }, cx)
            })
            .collect();
        let tops = Paint::TOPS
            .into_iter()
            .map(|top| self.dot(theme, "top", top, Character { top, ..worn }, cx))
            .collect();
        let bodies = Paint::BODIES
            .into_iter()
            .map(|body| self.dot(theme, "body", body, Character { body, ..worn }, cx))
            .collect();
        let textures = Texture::ALL
            .into_iter()
            .map(|texture| {
                let id = format!("texture-{}", texture.name());
                self.choice(theme, id, Character { texture, ..worn }, cx)
            })
            .collect();
        vec![
            (
                said.presets,
                line(presets).max_w(px(PRESETS_IN_A_ROW * (TILE + GAP) - GAP)),
            ),
            (said.kind, line(kinds)),
            (said.top_paint, line(tops)),
            (said.body_paint, line(bodies)),
            (said.texture, line(textures)),
        ]
    }

    fn choice(
        &self,
        theme: &Theme,
        id: String,
        character: Character,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = standing(theme, character, theme.surface, SWATCH);
        self.chooser(theme, id, MD_RADIUS + 2. * RING, shown, character, cx)
    }

    fn dot(
        &self,
        theme: &Theme,
        part: &str,
        shown: Paint,
        character: Character,
        cx: &mut Context<Self>,
    ) -> Div {
        let dot = div().size(px(DOT)).rounded_full().bg(paint(shown, theme));
        let id = format!("{part}-{}", shown.name());
        self.chooser(theme, id, DOT, dot, character, cx)
    }

    fn chooser(
        &self,
        theme: &Theme,
        id: String,
        radius: f32,
        shown: Div,
        character: Character,
        cx: &mut Context<Self>,
    ) -> Div {
        let chosen = character == identity::character();
        let selector = id.clone();
        div().child(
            div()
                .id(SharedString::from(id))
                .debug_selector(move || selector.clone())
                .p(px(RING))
                .rounded(px(radius + RING))
                .cursor_pointer()
                .child(
                    div()
                        .p(px(RING))
                        .rounded(px(radius))
                        .when(chosen, |ring| ring.bg(theme.primary))
                        .child(
                            div()
                                .p(px(RING))
                                .rounded(px(radius - RING))
                                .when(chosen, |gap| gap.bg(theme.surface))
                                .child(shown),
                        ),
                )
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.dress(character, cx))),
        )
    }
}
