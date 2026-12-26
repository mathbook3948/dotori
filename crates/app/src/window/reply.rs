//! Answering one line of the conversation: the menu a right click on a line opens, the line being
//! answered above the composer, and the line a sent message answers, shown above that message.

use dotori_link::quote::QuoteForm;
use dotori_link::quote::SpeakerForm;
use dotori_link::window::ToWindow;
use gpui::Div;
use gpui::FontWeight;
use gpui::Pixels;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use crate::identity;
use crate::past::text_of;
use crate::routines::ROUTINE;
use crate::window::icons::REPLY_ICON;
use crate::window::line::line;
use crate::window::theme::Theme;
use crate::words::words;

/// The height of a row of a line's menu.
pub(super) const MENU_ROW: f32 = 32.;
/// How far the rows of a line's menu sit in from its edge.
pub(super) const MENU_EDGE: f32 = 4.;
/// How wide a line's menu is.
pub(super) const MENU_WIDTH: f32 = 160.;
const ICON: f32 = 14.;

/// What answering line `line` quotes: the owner's words, dotori's reply or what a routine said,
/// never a card, a tool line or the traffic of a channel that is answered there. A message of files
/// alone is quoted by their names.
pub(super) fn quote_of(line: &ToWindow) -> Option<QuoteForm> {
    let text = text_of(line)?;
    let (by, files, at) = match line {
        ToWindow::Owner { files, at, .. } => (SpeakerForm::Owner, files.as_slice(), *at),
        ToWindow::Reply { files, at, .. } => (SpeakerForm::Dotori, files.as_slice(), *at),
        ToWindow::Traffic { channel, at, .. } if channel == ROUTINE => {
            (SpeakerForm::Dotori, &[][..], *at)
        }
        ToWindow::Traffic {
            channel, who, at, ..
        } if channel == crate::topics::TOPIC && who == "dotori" => {
            (SpeakerForm::Dotori, &[][..], *at)
        }
        _ => return None,
    };
    let said = if text.trim().is_empty() {
        files
            .iter()
            .map(|file| file.rsplit(['/', '\\']).next().unwrap_or(file))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        text.to_owned()
    };
    (!said.trim().is_empty()).then(|| QuoteForm::new(by, &said, at))
}

/// The last of `lines` that `quote` quotes.
pub(super) fn quoted_line(lines: &[ToWindow], quote: &QuoteForm) -> Option<usize> {
    lines
        .iter()
        .rposition(|line| quote_of(line).as_ref() == Some(quote))
}

fn speaker(by: SpeakerForm) -> SharedString {
    match by {
        SpeakerForm::Owner => SharedString::new_static(words().chat.me),
        SpeakerForm::Dotori => SharedString::from(identity::name()),
    }
}

fn said(theme: &Theme, quote: &QuoteForm) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .text_size(px(12.))
        .line_height(px(16.))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(line(speaker(quote.by))),
        )
        .child(
            div()
                .text_color(theme.muted)
                .child(line(quote.text.clone())),
        )
}

/// The line a sent message answers, shown above the message.
pub(super) fn quoted(
    theme: &Theme,
    id: impl Into<SharedString>,
    quote: &QuoteForm,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector.clone())
        .flex()
        .items_start()
        .gap_2()
        .px_3()
        .py_1p5()
        .rounded_xl()
        .bg(theme.bubble)
        .cursor_pointer()
        .child(
            svg()
                .path(REPLY_ICON)
                .flex_none()
                .mt(px(1.))
                .size(px(ICON))
                .text_color(theme.muted),
        )
        .child(said(theme, quote))
}

/// The line being answered, at the top of the composer, with what stops answering it at the end.
/// Its corners are `radius`, so they run alongside the composer's.
pub(super) fn answering(
    theme: &Theme,
    quote: &QuoteForm,
    radius: Pixels,
    stop: impl IntoElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .pl_2()
        .pr_0p5()
        .py_1()
        .rounded(radius)
        .bg(theme.bubble)
        .child(
            svg()
                .path(REPLY_ICON)
                .flex_none()
                .size(px(ICON))
                .text_color(theme.muted),
        )
        .child(said(theme, quote))
        .child(stop)
}

/// A row of a line's menu: its icon and its name.
pub(super) fn menu_row(
    theme: &Theme,
    id: &'static str,
    icon: &'static str,
    name: &'static str,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex_none()
        .h(px(MENU_ROW))
        .px_2p5()
        .flex()
        .items_center()
        .gap_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|row| row.bg(theme.bubble))
        .child(
            svg()
                .path(icon)
                .flex_none()
                .size(px(ICON))
                .text_color(theme.muted),
        )
        .child(div().flex_1().min_w_0().child(line(name)))
}

#[cfg(test)]
#[path = "reply.test.rs"]
mod tests;
