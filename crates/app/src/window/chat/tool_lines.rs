//! How a tool call shows in the conversation: what it returned, whether the owner allowed it,
//! and the output of a command it ran.

use gpui::AnyElement;
use gpui::Context;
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
use crate::window::long::first_rows;
use crate::window::parts::prose_in;
use crate::window::select::Pen;
use crate::window::theme::Theme;
use crate::worded::outcome::Came;
use crate::worded::outcome::Tone;
use crate::worded::outcome::came;
use crate::words::words;

use super::ChatView;
use super::ROW_ICON;
use super::unfold::Place;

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

impl ChatView {
    pub(super) fn decided_row(
        &self,
        theme: &Theme,
        n: usize,
        (tool, text): (&str, &str),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> (Div, Option<Hover>) {
        let came = came(tool, text);
        let copied = came.copied();
        let (icon, said, tone) = decided_heading(&came);
        let ink = match tone {
            Tone::Warn => theme.warn,
            Tone::Danger => theme.danger,
            Tone::Ok | Tone::Quiet => theme.muted,
        };
        let gave = self.came_outputs(theme, n, &came, pen, cx);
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

    pub(super) fn came_view(
        &self,
        theme: &Theme,
        n: usize,
        came: &Came,
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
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
        let body = self.came_body(theme, theme.canvas, n, came, pen, cx);
        let streams = came
            .streams
            .iter()
            .enumerate()
            .map(|(stream, (label, output))| {
                let name = format!("output-{stream}");
                let place = Place {
                    line: n,
                    name: &name,
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(theme.muted).child(*label))
                    .child(self.output_box(theme, theme.canvas, place, output, pen, cx))
                    .into_any_element()
            });
        status
            .into_iter()
            .chain(failed)
            .chain(body)
            .chain(streams)
            .collect()
    }

    fn came_outputs(
        &self,
        theme: &Theme,
        n: usize,
        came: &Came,
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let stdout = words().chat.stdout;
        let body = self.came_body(theme, theme.surface, n, came, pen, cx);
        let streams = came
            .streams
            .iter()
            .enumerate()
            .map(|(stream, (label, output))| {
                let name = format!("output-{stream}");
                let place = Place {
                    line: n,
                    name: &name,
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(*label != stdout, |stream| {
                        stream.child(div().text_xs().text_color(theme.muted).child(*label))
                    })
                    .child(self.output_box(theme, theme.surface, place, output, pen, cx))
                    .into_any_element()
            });
        body.into_iter().chain(streams).collect()
    }

    fn came_body(
        &self,
        theme: &Theme,
        fill: Rgba,
        n: usize,
        came: &Came,
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let body = came.body.as_str();
        if body.trim().is_empty() {
            return None;
        }
        Some(if first_rows(body).is_none() {
            prose_in(body, Some(pen)).into_any_element()
        } else {
            let place = Place {
                line: n,
                name: "body",
            };
            self.output_box(theme, fill, place, body, pen, cx)
                .into_any_element()
        })
    }
}

#[cfg(test)]
#[path = "tool_lines.test.rs"]
mod tests;
