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
use crate::topics;
use crate::topics::TOPIC;
use crate::window::icons::REPLY_ICON;
use crate::window::line::line;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::MENU_ROW;
use crate::window::tokens::MENU_WIDTH;
use crate::window::tokens::MESSAGE_RADIUS;
use crate::window::tokens::QUOTE;
use crate::window::tokens::QUOTE_LAP;
use crate::window::tokens::SMALL_BUTTON_ICON;
use crate::words::words;

/// How far the rows of a line's menu sit in from its edge.
pub(super) const MENU_EDGE: f32 = 4.;

/// What answering line `line` quotes: anything said in the conversation, here or in another
/// channel, never a card or a tool line. A message of files alone is quoted by their names.
pub(super) fn quote_of(line: &ToWindow) -> Option<QuoteForm> {
    let text = text_of(line)?;
    let (by, files, at, said_in) = match line.itself() {
        ToWindow::Owner { files, at, .. } => (SpeakerForm::Owner, files, *at, None),
        ToWindow::Reply { files, at, .. } => (SpeakerForm::Dotori, files, *at, None),
        ToWindow::Traffic {
            channel,
            place,
            who,
            files,
            at,
            ..
        } => {
            let by = if who == "dotori" || channel == TOPIC {
                SpeakerForm::Dotori
            } else {
                SpeakerForm::Owner
            };
            (by, files, *at, Some((channel.as_str(), place.clone())))
        }
        _ => return None,
    };
    let said_in = match line {
        ToWindow::From { topic, .. } => Some((TOPIC, topics::reply_place(topic))),
        _ => said_in,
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
    if said.trim().is_empty() {
        return None;
    }
    let quote = QuoteForm::new(by, &said, at);
    Some(match said_in {
        Some((channel, place)) => quote.from_place(channel, &place),
        None => quote,
    })
}

/// The last of `lines` that `quote` quotes.
pub(super) fn quoted_line(lines: &[ToWindow], quote: &QuoteForm) -> Option<usize> {
    lines
        .iter()
        .rposition(|line| quote_of(line).is_some_and(|made| made.quotes_same(quote)))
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
                .child(line(quote.opening().to_owned())),
        )
}

/// The box of the line a sent message answers, which `said` fills. The message stands under it or,
/// when it `laps`, lies over its bottom end, so the two can each be as wide as their own words.
/// The part under the message is no part of `said`, so a press on the message never reaches it.
pub(super) fn quoted(theme: &Theme, laps: bool, said: impl IntoElement) -> Div {
    div()
        .max_w(px(QUOTE))
        .rounded(px(MESSAGE_RADIUS))
        .bg(theme.bubble)
        .when(laps, |quoted| quoted.pb(px(QUOTE_LAP + 4.)))
        .child(said)
}

/// What [`quoted`] shows: who said the line and how it starts.
pub(super) fn quoted_said(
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
        .rounded(px(MESSAGE_RADIUS))
        .cursor_pointer()
        .child(
            svg()
                .path(REPLY_ICON)
                .flex_none()
                .mt(px(1.))
                .size(px(SMALL_BUTTON_ICON))
                .text_color(theme.muted),
        )
        .child(said(theme, quote).flex_initial())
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
                .size(px(SMALL_BUTTON_ICON))
                .text_color(theme.muted),
        )
        .child(said(theme, quote))
        .child(stop)
}

/// A row of a line's menu: its icon and its name.
/// The card a menu of [`menu_row`]s floats on.
pub(super) fn menu_card(theme: &Theme, id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .occlude()
        .w(px(MENU_WIDTH))
        .p(px(MENU_EDGE))
        .flex()
        .flex_col()
        .rounded_lg()
        .card(theme)
        .text_color(theme.text)
}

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
                .size(px(SMALL_BUTTON_ICON))
                .text_color(theme.muted),
        )
        .child(div().flex_1().min_w_0().child(line(name)))
}

#[cfg(test)]
#[path = "reply.test.rs"]
mod tests;
