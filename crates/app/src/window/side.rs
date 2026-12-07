//! The side panel of the chat window: the routines that run next and the facts dotori
//! remembered lately. It shows only where the
//! window is wide enough that it takes no width from the conversation, and says nothing for a
//! part with nothing in it.

use std::sync::Arc;

use dotori_memory::Memory;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::Pixels;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use jiff::Timestamp;

use crate::home::Home;
use crate::routines::Routines;
use crate::window::chat::ChatView;
use crate::window::chat::EDGE;
use crate::window::chat::TOP_GAP;
use crate::window::chrome::TOP_HEIGHT;
use crate::window::memory;
use crate::window::parts::CLOCK_ICON;
use crate::window::parts::NOTEBOOK_ICON;
use crate::window::parts::prose;
use crate::window::routines::next_run_parts;
use crate::window::settings::Part;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
use crate::window::tokens::SIDEBAR;
use crate::window::when::day_name;
use crate::words::words;

const LISTED: usize = 3;
const RIGHT: f32 = EDGE / 2.;
const INNER: f32 = SIDEBAR - EDGE - RIGHT;
const SMALL: (f32, f32) = (13., 18.);
const GAP: f32 = 16.;
const PAD: f32 = 8.;
const MD: f32 = 8.;
const XL: f32 = 16.;
const BADGE: (f32, f32) = (48., 40.);
const FACT_CHARS: usize = 44;

/// Whether a window `width` wide holds the panel and a whole conversation column with its edges.
pub(crate) fn fits(width: Pixels) -> bool {
    width >= px(SIDEBAR + COLUMN + 2. * EDGE)
}

/// A row of the panel: a title, and when it is for or from when that is not plain from the row.
/// `day` is left out for today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) title: String,
    pub(crate) clock: Option<String>,
    pub(crate) day: Option<String>,
}

fn unless_today(day: String) -> Option<String> {
    (day != words().routines.today).then_some(day)
}

/// What the routines and the memory hold, as the panel lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) routines: Vec<Row>,
    pub(crate) remembered: Vec<Row>,
}

/// Reads what the panel lists. It holds the memory it reads, so a read only asks it.
#[derive(Clone)]
pub(crate) struct Keeper {
    routines: Arc<Routines>,
    memory: Arc<Memory>,
}

impl Keeper {
    pub(crate) fn of(home: &Home) -> Self {
        Self {
            routines: Routines::of(home),
            memory: memory::read_only(home),
        }
    }

    /// The next routines, soonest first, and the newest facts. What cannot be read is left out.
    pub(crate) fn read(&self) -> Held {
        let zone = self.routines.zone();
        let now = Timestamp::now();
        let today = now.to_zoned_datetime(zone.clone()).date();
        let mut next: Vec<(i64, Row)> = self
            .routines
            .list()
            .unwrap_or_default()
            .routines
            .iter()
            .filter_map(|routine| {
                let at = routine.next(&zone, now)?;
                let (day, clock) = next_run_parts(routine, &zone, now)?;
                Some((
                    at,
                    Row {
                        title: routine.meta.name.clone(),
                        clock: Some(clock),
                        day: unless_today(day),
                    },
                ))
            })
            .collect();
        next.sort_by_key(|(at, _)| *at);
        let remembered = self
            .memory
            .latest_facts(LISTED as u64)
            .unwrap_or_default()
            .into_iter()
            .map(|fact| Row {
                title: fact.text.split_whitespace().collect::<Vec<_>>().join(" "),
                clock: None,
                day: Timestamp::from_millisecond(fact.created_ms)
                    .ok()
                    .and_then(|at| {
                        unless_today(day_name(at.to_zoned_datetime(zone.clone()).date(), today))
                    }),
            })
            .collect();
        Held {
            routines: next.into_iter().take(LISTED).map(|(_, row)| row).collect(),
            remembered,
        }
    }
}

impl Held {
    fn nothing(&self) -> bool {
        self.routines.is_empty() && self.remembered.is_empty()
    }
}

/// The panel, or nothing when there is nothing to say.
pub(crate) fn panel(
    held: &Held,
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> Option<Stateful<Div>> {
    if held.nothing() {
        return None;
    }
    let all = &words().chat;
    let sections = [
        section(
            theme,
            "side-routines",
            all.side_routines,
            Part::Routines,
            &held.routines,
            cx,
        ),
        section(
            theme,
            "side-memory",
            all.side_remembered,
            Part::Memory,
            &held.remembered,
            cx,
        ),
    ];
    Some(
        div()
            .id("side")
            .debug_selector(|| String::from("side"))
            .flex_none()
            .w(px(SIDEBAR))
            .h_full()
            .flex()
            .flex_col()
            .pl(px(EDGE))
            .pr(px(RIGHT))
            .pt(px(TOP_HEIGHT + TOP_GAP))
            .pb(px(EDGE))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    .w(px(INNER))
                    .p(px(PAD))
                    .rounded(px(XL))
                    .card(theme)
                    .children(sections.into_iter().flatten()),
            ),
    )
}

fn section(
    theme: &Theme,
    id: &'static str,
    heading: &'static str,
    part: Part,
    rows: &[Row],
    cx: &mut Context<ChatView>,
) -> Option<Div> {
    if rows.is_empty() {
        return None;
    }
    let open =
        move |view: &mut ChatView, _: &ClickEvent, _: &mut Window, cx: &mut Context<ChatView>| {
            view.open_settings(Some(part), cx)
        };
    let routines = rows.iter().any(|row| row.clock.is_some());
    let title = div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(PAD))
        .py(px(4.))
        .rounded(px(MD))
        .cursor_pointer()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted)
        .hover(|title| title.bg(theme.bubble))
        .on_click(cx.listener(open))
        .child(
            svg()
                .path(if routines { CLOCK_ICON } else { NOTEBOOK_ICON })
                .flex_none()
                .size(px(13.))
                .text_color(theme.muted),
        )
        .child(heading);
    let mut list = div().flex().flex_col().child(title);
    for (n, row) in rows.iter().enumerate() {
        let body = div()
            .id(SharedString::from(format!("{id}-{n}")))
            .debug_selector(move || format!("{id}-{n}"))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(PAD))
            .py(px(7.))
            .rounded(px(MD))
            .cursor_pointer()
            .text_size(px(SMALL.0))
            .line_height(px(SMALL.1))
            .hover(|row| row.bg(theme.bubble))
            .on_click(cx.listener(open));
        let body = match &row.clock {
            Some(clock) => {
                let (half, hour) = clock.split_once(' ').unwrap_or(("", clock));
                body.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(px(BADGE.0))
                        .h(px(BADGE.1))
                        .rounded(px(MD))
                        .bg(theme.tile())
                        .child(
                            div()
                                .text_size(px(11.))
                                .line_height(px(14.))
                                .child(half.to_owned()),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(hour.to_owned()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(prose(&row.title).max_h(px(2. * SMALL.1)).overflow_hidden())
                        .children(row.day.clone().map(|day| {
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(theme.muted)
                                .child(day)
                        })),
                )
            }
            None => body.items_start().child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        prose(&cut_at_word(&row.title, FACT_CHARS))
                            .max_h(px(4. * SMALL.1))
                            .overflow_hidden(),
                    )
                    .children(row.day.clone().map(|day| {
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(day)
                    })),
            ),
        };
        list = list.child(body);
    }
    Some(list)
}

fn cut_at_word(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let mut kept = String::new();
    for word in text.split(' ') {
        if !kept.is_empty() {
            if kept.chars().count() + 1 + word.chars().count() > most {
                break;
            }
            kept.push(' ');
        }
        kept.push_str(word);
    }
    format!("{kept}…")
}

#[cfg(test)]
#[path = "side.test.rs"]
mod tests;
