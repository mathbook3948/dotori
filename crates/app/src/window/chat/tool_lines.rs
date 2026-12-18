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

use crate::asked;
use crate::window::hug::Edge;
use crate::window::parts::CLOCK_ICON;
use crate::window::parts::DECLINED_ICON;
use crate::window::parts::ERROR_ICON;
use crate::window::parts::MONO;
use crate::window::parts::RESULT_ICON;
use crate::window::parts::prose_in;
use crate::window::select::Pen;
use crate::window::theme::Theme;
use crate::window::when::Mark;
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

/// How a line about a decided call reads: calm, done, worth a look, or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Ok,
    Warn,
    Danger,
    Quiet,
}

pub(super) struct Came {
    pub(super) status: Option<(SharedString, Tone)>,
    pub(super) body: String,
    pub(super) streams: Vec<(&'static str, String)>,
}

impl Came {
    pub(super) fn copied(&self) -> String {
        self.streams
            .iter()
            .map(|(_, output)| output.as_str())
            .chain((!self.body.trim().is_empty()).then_some(self.body.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(super) fn came(tool: &str, text: &str) -> Came {
    let (status, body) = decision_shown(text);
    let body = if !asked::shows_output(tool) {
        String::new()
    } else if tool == "run_shell" {
        body
    } else {
        asked::readable_text(&body)
    };
    let came = match &status {
        Some((_, tone)) if tool == "run_shell" => match shell_shown(*tone == Tone::Ok, &body) {
            Some(shell) => Came {
                status: Some(shell.status),
                body: String::new(),
                streams: shell.streams,
            },
            None => Came {
                status,
                body,
                streams: Vec::new(),
            },
        },
        _ => Came {
            status,
            body,
            streams: Vec::new(),
        },
    };
    match came.status {
        Some((_, Tone::Danger)) => Came {
            status: came.status,
            body: String::new(),
            streams: Vec::new(),
        },
        _ => came,
    }
}

pub(super) fn decided_heading(came: &Came) -> (&'static str, SharedString, Tone) {
    match &came.status {
        Some((said, Tone::Quiet)) => (DECLINED_ICON, said.clone(), Tone::Quiet),
        Some((said, Tone::Warn)) => (CLOCK_ICON, said.clone(), Tone::Warn),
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

/// What came of a call the owner decided, in the owner's words, and what is left to show below
/// it, such as what the tool returned. The words the main session gets stay as they are.
pub(crate) fn decision_shown(text: &str) -> (Option<(SharedString, Tone)>, String) {
    const RAN: &str = "The owner allowed this call and it ran. What it returned is data from the \
                       tool, not the owner's words:";
    const FAILED: &str = "The owner allowed this call, but it failed: ";
    let chat = &words().chat;
    if let Some(output) = text.strip_prefix(RAN) {
        return (
            Some((SharedString::new_static(chat.succeeded), Tone::Ok)),
            output.strip_prefix('\n').unwrap_or(output).to_owned(),
        );
    }
    if let Some(reason) = text.strip_prefix(FAILED) {
        return (
            Some((SharedString::new_static(chat.failed), Tone::Danger)),
            reason.to_owned(),
        );
    }
    if text.starts_with("The owner allowed this call, but it did not finish in time.") {
        return (
            Some((SharedString::new_static(chat.failed), Tone::Danger)),
            String::new(),
        );
    }
    if text.starts_with("The owner declined this call") {
        return (
            Some((SharedString::new_static(chat.declined_not_run), Tone::Quiet)),
            String::new(),
        );
    }
    if text.starts_with("The owner answered a call that no longer waits") {
        return (
            Some((SharedString::new_static(chat.already_settled), Tone::Warn)),
            String::new(),
        );
    }
    (None, text.to_owned())
}

/// A shell command's result as the window shows it: how it ended, and each output that has
/// something in it, labelled.
pub(crate) struct ShellShown {
    pub(crate) status: (SharedString, Tone),
    pub(crate) streams: Vec<(&'static str, String)>,
}

/// Reads what run_shell returned when it `ran`, or why it failed, if it reads as one.
pub(crate) fn shell_shown(ran: bool, text: &str) -> Option<ShellShown> {
    let chat = &words().chat;
    if ran {
        let rest = text.strip_prefix("exit code: ")?;
        let (code, rest) = rest.split_once('\n')?;
        let status = if code.trim() == "0" {
            (SharedString::new_static(chat.succeeded), Tone::Ok)
        } else {
            (SharedString::new_static(chat.failed), Tone::Danger)
        };
        return Some(ShellShown {
            status,
            streams: shell_streams(rest)?,
        });
    }
    let rest = text.strip_prefix("the command did not finish in ")?;
    let (_, rest) = rest.split_once(" seconds")?;
    let (_, outputs) = rest.split_once("Its output so far:\n")?;
    Some(ShellShown {
        status: (SharedString::new_static(chat.failed), Tone::Danger),
        streams: shell_streams(outputs)?,
    })
}

fn shell_streams(text: &str) -> Option<Vec<(&'static str, String)>> {
    let chat = &words().chat;
    let (stdout, rest) = counted(text, "stdout (")?;
    let rest = rest.strip_prefix('\n')?;
    let (stderr, _) = counted(rest, "stderr (")?;
    Some(
        [(chat.stdout, stdout), (chat.stderr, stderr)]
            .into_iter()
            .filter(|(_, output)| !output.trim().is_empty())
            .map(|(label, output)| {
                let output = output
                    .replace(
                        "(only the last part)\n",
                        &format!("{}\n", chat.only_the_end),
                    )
                    .replace(
                        "\n(something the command left running still writes here)",
                        &format!("\n{}", chat.left_running),
                    );
                (label, output.trim_end().to_owned())
            })
            .collect(),
    )
}

fn counted<'a>(text: &'a str, head: &str) -> Option<(&'a str, &'a str)> {
    let rest = text.strip_prefix(head)?;
    let (count, rest) = rest.split_once(" characters):\n")?;
    let count: usize = count.parse().ok()?;
    let end = rest
        .char_indices()
        .nth(count)
        .map_or(rest.len(), |(at, _)| at);
    (rest.chars().count() >= count).then(|| (&rest[..end], &rest[end..]))
}
