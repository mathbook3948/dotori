//! The body of a card that asks the owner to save, change, remove or add a skill: what would be
//! saved, whole, so the owner decides on exactly that. A card that changes part of a file shows
//! the skill's name and that part, not the description it keeps.

use gpui::Div;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;

use crate::asked::SkillCard;
use crate::asked::SkillFile;
use crate::asked::shown_word;
use crate::skill_tools::Shown;
use crate::window::line::Elide;
use crate::window::line::line;
use crate::window::parts::MONO;
use crate::window::parts::prose_in;
use crate::window::rich::rich;
use crate::window::select::Pen;
use crate::window::theme::Theme;
use crate::window::wheel::Scroller;
use crate::window::wheel::Wheels;
use crate::words::words;
use gpui::px;

const BODY_HEIGHT: f32 = 260.;
const PART_HEIGHT: f32 = 150.;
const FILE_HEIGHT: f32 = 180.;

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

fn bounded(wheels: &Wheels, id: String, theme: &Theme, fill: gpui::Rgba, height: f32) -> Scroller {
    wheels
        .scroller(SharedString::from(id.clone()))
        .debug_selector(move || id.clone())
        .max_h(px(height))
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(fill)
        .text_color(theme.text)
}

fn code(text: &str, pen: &Pen) -> Div {
    div()
        .font_family(MONO)
        .text_size(px(12.5))
        .line_height(px(19.))
        .child(prose_in(text, Some(pen)))
}

/// The card's body for `card`, which `id` names among the cards of the chat.
pub(crate) fn skill_view(
    theme: &Theme,
    wheels: &Wheels,
    id: u64,
    card: &SkillCard,
    pen: &Pen,
) -> Div {
    let chat = &words().chat;
    let mut view = div().flex().flex_col().gap_3().min_w_0();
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
            .when(card.edit.is_none(), |head| {
                head.child(prose_in(&card.description, Some(pen)))
            })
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
    if let Some(body) = &card.body {
        view = view.child(labelled(
            theme,
            chat.skill_body_field,
            bounded(
                wheels,
                format!("skill-body-{id}"),
                theme,
                theme.canvas,
                BODY_HEIGHT,
            )
            .child(rich(body, theme, pen)),
        ));
    }
    if let Some(edit) = &card.edit {
        view = view.child(labelled(
            theme,
            chat.skill_file_field,
            div()
                .font_family(MONO)
                .text_size(px(12.5))
                .child(SharedString::from(edit.file.clone())),
        ));
        if !edit.old.is_empty() {
            view = view.child(labelled(
                theme,
                chat.old_field,
                bounded(
                    wheels,
                    format!("skill-old-{id}"),
                    theme,
                    theme.danger_soft,
                    PART_HEIGHT,
                )
                .child(code(&edit.old, pen)),
            ));
        }
        if !edit.new.is_empty() {
            view = view.child(labelled(
                theme,
                chat.new_field,
                bounded(
                    wheels,
                    format!("skill-new-{id}"),
                    theme,
                    theme.ok_soft,
                    PART_HEIGHT,
                )
                .child(code(&edit.new, pen)),
            ));
        }
    }
    if !card.files.is_empty() {
        view = view.child(labelled(
            theme,
            chat.skill_files_field,
            div().flex().flex_col().gap_2().children(
                card.files
                    .iter()
                    .enumerate()
                    .map(|(n, file)| file_view(theme, wheels, id, n, file, pen)),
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

fn file_view(
    theme: &Theme,
    wheels: &Wheels,
    id: u64,
    n: usize,
    file: &SkillFile,
    pen: &Pen,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(file_row(theme, id, n, &file.path, file.shown))
        .children(file.text.as_ref().map(|text| {
            bounded(
                wheels,
                format!("skill-file-text-{id}-{n}"),
                theme,
                theme.canvas,
                FILE_HEIGHT,
            )
            .child(code(text, pen))
        }))
}

fn file_row(theme: &Theme, id: u64, n: usize, path: &str, shown: Option<Shown>) -> Div {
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
                .child(line(SharedString::from(path.to_owned())).elide(Elide::Path)),
        )
        .children(shown.map(|shown| {
            div()
                .flex_none()
                .text_xs()
                .text_color(theme.muted)
                .child(shown_word(shown))
        }))
}
