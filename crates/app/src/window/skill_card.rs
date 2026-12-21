//! The body of a card that asks the owner to save, change, remove or add a skill: what the
//! skill is for, where it comes from and which of its other files it brings or changes. The
//! instructions a skill gives the model stay off the card, as they stay off every other card.

use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;

use crate::asked::SkillCard;
use crate::asked::SkillFile;
use crate::asked::shown_word;
use crate::window::line::Elide;
use crate::window::line::line;
use crate::window::parts::MONO;
use crate::window::parts::prose_in;
use crate::window::select::Pen;
use crate::window::theme::Theme;
use crate::words::words;
use gpui::px;

fn labelled(theme: &Theme, label: &str, shown: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(SharedString::from(label.to_owned())),
        )
        .child(shown)
}

/// The card's body for `card`, which `id` names among the cards of the chat.
pub(crate) fn skill_view(theme: &Theme, id: u64, card: &SkillCard, pen: &Pen) -> Div {
    let chat = &words().chat;
    let mut view = div()
        .debug_selector(move || format!("skill-{id}"))
        .flex()
        .flex_col()
        .gap_3()
        .min_w_0();
    view = view.child(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .font_family(MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(prose_in(&card.name, Some(pen))),
            )
            .child(prose_in(&card.description, Some(pen)))
            .children(card.origin.as_ref().map(|origin| {
                div()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(SharedString::from((chat.skill_origin_note)(origin)))
            })),
    );
    if let Some(source) = &card.source {
        view = view.child(labelled(
            theme,
            chat.skill_source_field,
            div()
                .min_w_0()
                .font_family(MONO)
                .text_size(px(12.5))
                .child(line(SharedString::from(source.clone()))),
        ));
    }
    if !card.files.is_empty() {
        view = view.child(labelled(
            theme,
            chat.skill_files_field,
            div().flex().flex_col().gap_1().children(
                card.files
                    .iter()
                    .enumerate()
                    .map(|(n, file)| file_row(theme, id, n, file)),
            ),
        ));
    }
    if !card.skipped.is_empty() {
        view = view.child(labelled(
            theme,
            chat.skill_skipped_field,
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(prose_in(&card.skipped.join(", "), Some(pen))),
        ));
    }
    view
}

fn file_row(theme: &Theme, id: u64, n: usize, file: &SkillFile) -> Div {
    div()
        .debug_selector(move || format!("skill-file-{id}-{n}"))
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family(MONO)
                .text_size(px(12.5))
                .child(line(SharedString::from(file.path.clone())).elide(Elide::Path)),
        )
        .children(file.shown.map(|shown| {
            div()
                .flex_none()
                .text_xs()
                .text_color(theme.muted)
                .child(shown_word(shown))
        }))
}
