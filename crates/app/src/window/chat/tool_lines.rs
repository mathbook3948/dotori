//! How a tool call shows in the conversation: what it returned, whether the owner allowed it,
//! and the output of a command it ran.

use gpui::AnyElement;
use gpui::Div;
use gpui::FontWeight;
use gpui::Rgba;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::when::Mark;
use crate::window::hug::Edge;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::DECLINED_ICON;
use crate::window::icons::ERROR_ICON;
use crate::window::icons::RESULT_ICON;
use crate::window::parts::MONO;
use crate::window::parts::prose_in;
use crate::window::select::Pen;
use crate::window::theme::Theme;
use crate::worded::outcome::Came;
use crate::worded::outcome::Tone;
use crate::worded::outcome::came;
use crate::words::words;

use super::ROW_ICON;

pub(super) fn decided_row(
    theme: &Theme,
    (tool, text): (&str, &str),
    pen: &Pen,
) -> (Div, Option<Hover>) {
    let came = came(tool, text);
    let copied = came.copied();
    let (icon, said, tone) = decided_heading(&came);
    let ink = match tone {
        Tone::Warn => theme.warn,
        Tone::Danger => theme.danger,
        Tone::Ok | Tone::Quiet => theme.muted,
    };
    let gave = came_outputs(theme, came, pen);
    let body = div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(20.))
                .text_size(px(13.))
                .text_color(ink)
                .child(
                    svg()
                        .path(icon)
                        .flex_none()
                        .size(px(ROW_ICON))
                        .text_color(ink),
                )
                .child(said),
        )
        .when(!gave.is_empty(), |row| {
            row.child(div().pt_1p5().flex().flex_col().gap_1p5().children(gave))
        });
    let hover = Hover {
        copy: (!copied.is_empty()).then_some(copied),
        edge: Edge::Start,
    };
    (body, Some(hover))
}

pub(super) struct Hover {
    pub(super) copy: Option<String>,
    pub(super) edge: Edge,
}

fn decided_heading(came: &Came) -> (&'static str, SharedString, Tone) {
    match &came.status {
        Some((said, Tone::Quiet)) => (DECLINED_ICON, SharedString::new_static(said), Tone::Quiet),
        Some((said, Tone::Warn)) => (CLOCK_ICON, SharedString::new_static(said), Tone::Warn),
        Some((_, Tone::Danger)) => (
            ERROR_ICON,
            SharedString::new_static(words().chat.error),
            Tone::Danger,
        ),
        _ => (
            RESULT_ICON,
            SharedString::new_static(words().chat.result),
            Tone::Quiet,
        ),
    }
}

pub(super) fn failure_line(theme: &Theme, mark: &Mark) -> Div {
    div()
        .debug_selector(|| String::from("failure-line"))
        .flex()
        .items_center()
        .gap_1p5()
        .h(px(20.))
        .text_xs()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.danger)
                .child(
                    svg()
                        .path(ERROR_ICON)
                        .flex_none()
                        .size(px(ROW_ICON))
                        .text_color(theme.danger),
                )
                .child(words().chat.no_answer),
        )
        .children(mark.time.as_ref().map(|time| {
            div()
                .text_color(theme.muted)
                .child(SharedString::from(format!("\u{b7} {time}")))
        }))
}

pub(super) fn came_view(theme: &Theme, came: Came, pen: &Pen) -> Vec<AnyElement> {
    let failed = matches!(came.status, Some((_, Tone::Danger)));
    let status = came
        .status
        .filter(|(_, tone)| matches!(tone, Tone::Quiet | Tone::Warn))
        .map(|(words, tone)| {
            div()
                .debug_selector(|| String::from("came-status"))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(match tone {
                    Tone::Warn => theme.warn,
                    Tone::Ok | Tone::Danger | Tone::Quiet => theme.muted,
                })
                .child(words)
                .into_any_element()
        });
    let failed = failed.then(|| {
        div()
            .debug_selector(|| String::from("came-error"))
            .flex()
            .items_center()
            .gap_1p5()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.danger)
            .child(
                svg()
                    .path(ERROR_ICON)
                    .flex_none()
                    .size(px(ROW_ICON))
                    .text_color(theme.danger),
            )
            .child(words().chat.error)
            .into_any_element()
    });
    let body =
        (!came.body.trim().is_empty()).then(|| prose_in(&came.body, Some(pen)).into_any_element());
    let streams = came.streams.into_iter().map(|(label, output)| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().text_color(theme.muted).child(label))
            .child(output_box(theme.canvas, &output, pen))
            .into_any_element()
    });
    status
        .into_iter()
        .chain(failed)
        .chain(body)
        .chain(streams)
        .collect()
}

fn came_outputs(theme: &Theme, came: Came, pen: &Pen) -> Vec<AnyElement> {
    let stdout = words().chat.stdout;
    let body =
        (!came.body.trim().is_empty()).then(|| prose_in(&came.body, Some(pen)).into_any_element());
    let streams = came.streams.into_iter().map(|(label, output)| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .when(label != stdout, |stream| {
                stream.child(div().text_xs().text_color(theme.muted).child(label))
            })
            .child(output_box(theme.surface, &output, pen))
            .into_any_element()
    });
    body.into_iter().chain(streams).collect()
}

pub(super) fn output_box(fill: Rgba, output: &str, pen: &Pen) -> Div {
    div()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(fill)
        .font_family(MONO)
        .text_size(px(12.5))
        .line_height(px(19.))
        .child(prose_in(output, Some(pen)))
}

#[cfg(test)]
#[path = "tool_lines.test.rs"]
mod tests;
