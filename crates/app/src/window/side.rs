//! The side panel of the chat window: the routines that run next and the facts dotori
//! remembered lately, as a card floating at the window's top right. It shows only where the
//! window is wide enough that it takes no width from the conversation, and says nothing for a
//! part with nothing in it.

use std::sync::Arc;

use dotori_memory::Memory;
use gpui::App;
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
use jiff::civil::Date;
use jiff::civil::DateTime;

use crate::home::Home;
use crate::routines::Routines;
use crate::window::chat::ChatView;
use crate::window::chat::EDGE;
use crate::window::chat::TOP_GAP;
use crate::window::chrome::TOP_HEIGHT;
use crate::window::focus::TabStopExt;
use crate::window::memory;
use crate::window::parts::CLOCK_ICON;
use crate::window::parts::NOTEBOOK_ICON;
use crate::window::parts::prose;
use crate::window::routines::coming_day;
use crate::window::routines::next_at;
use crate::window::settings::Part;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
use crate::window::tokens::SIDEBAR;
use crate::window::when::day_name;
use crate::words::words;

const LISTED: usize = 3;
const FACTS: usize = 2;
const SMALL: (f32, f32) = (13., 18.);
const GAP: f32 = 8.;
const PAD: f32 = 8.;
const MD: f32 = 8.;
const XL: f32 = 16.;
const BADGE: f32 = 44.;
const FACT_CHARS: usize = 30;

/// Whether a window `width` wide holds the panel and a whole conversation column with its edges.
pub(crate) fn fits(width: Pixels) -> bool {
    width >= px(SIDEBAR + COLUMN + 2. * EDGE)
}

/// A routine as the panel lists it: its name and when it runs next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Coming {
    pub(crate) name: String,
    pub(crate) at: DateTime,
}

/// A fact as the panel lists it: its text on one line and the day it was learned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Learned {
    pub(crate) text: String,
    pub(crate) on: Date,
}

/// What the routines and the memory hold, as the panel lists it, read on `today`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) today: Date,
    pub(crate) routines: Vec<Coming>,
    pub(crate) remembered: Vec<Learned>,
}

/// Reads what the panel lists. It holds the memory it reads, so a read only asks it.
#[derive(Clone)]
pub(crate) struct Keeper {
    routines: Arc<Routines>,
    memory: Arc<Memory>,
}

impl Keeper {
    pub(crate) fn of(home: &Home, cx: &mut App) -> Self {
        Self {
            routines: Routines::of(home),
            memory: memory::shared(home, cx),
        }
    }

    /// The next routines, soonest first, and the newest facts. What cannot be read is left out.
    pub(crate) fn read(&self) -> Held {
        let zone = self.routines.zone();
        let now = Timestamp::now();
        let mut routines: Vec<Coming> = self
            .routines
            .list()
            .unwrap_or_default()
            .routines
            .iter()
            .filter_map(|routine| {
                Some(Coming {
                    name: routine.meta.name.clone(),
                    at: next_at(routine, &zone, now)?,
                })
            })
            .collect();
        routines.sort_by_key(|coming| coming.at);
        routines.truncate(LISTED);
        let remembered = self
            .memory
            .latest_facts(FACTS as u64)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|fact| {
                Some(Learned {
                    text: fact.text.split_whitespace().collect::<Vec<_>>().join(" "),
                    on: Timestamp::from_millisecond(fact.created_ms)
                        .ok()?
                        .to_zoned_datetime(zone.clone())
                        .date(),
                })
            })
            .collect();
        Held {
            today: now.to_zoned_datetime(zone).date(),
            routines,
            remembered,
        }
    }
}

/// The panel, or nothing when there is nothing to say.
pub(crate) fn panel(
    held: &Held,
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> Option<Stateful<Div>> {
    if held.routines.is_empty() && held.remembered.is_empty() {
        return None;
    }
    let all = &words().chat;
    let today = held.today;
    let routines = held.routines.iter().map(|coming| {
        let (half, face) = (words().routines.clock_apart)(coming.at.hour(), coming.at.minute());
        let day = (coming.at.date() != today).then(|| coming_day(coming.at.date(), today));
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        prose(&coming.name)
                            .max_h(px(2. * SMALL.1))
                            .overflow_hidden(),
                    )
                    .children(day.map(|day| quiet(day, theme))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_end()
                    .w(px(BADGE))
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .text_color(theme.muted)
                            .child(half),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(face)),
            )
    });
    let remembered = held.remembered.iter().map(|learned| {
        let day = (learned.on != today).then(|| day_name(learned.on, today));
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                prose(&cut_at_word(&learned.text, FACT_CHARS))
                    .max_h(px(4. * SMALL.1))
                    .overflow_hidden(),
            )
            .children(day.map(|day| quiet(day, theme)))
    });
    let sections = [
        section(
            theme,
            ("side-routines", CLOCK_ICON, all.side_routines),
            Part::Routines,
            routines.collect(),
            cx,
        ),
        section(
            theme,
            ("side-memory", NOTEBOOK_ICON, all.side_remembered),
            Part::Memory,
            remembered.collect(),
            cx,
        ),
    ];
    Some(
        div()
            .id("side")
            .debug_selector(|| String::from("side"))
            .flex_none()
            .w(px(SIDEBAR + 2. * EDGE))
            .h_full()
            .flex()
            .flex_col()
            .px(px(EDGE))
            .pt(px(TOP_HEIGHT + TOP_GAP))
            .pb(px(EDGE))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    .w(px(SIDEBAR))
                    .p(px(PAD))
                    .rounded(px(XL))
                    .card(theme)
                    .children(sections.into_iter().flatten()),
            ),
    )
}

fn quiet(day: String, theme: &Theme) -> Div {
    div()
        .truncate()
        .text_xs()
        .text_color(theme.muted)
        .child(day)
}

fn section(
    theme: &Theme,
    (id, icon, heading): (&'static str, &'static str, &'static str),
    part: Part,
    rows: Vec<Div>,
    cx: &mut Context<ChatView>,
) -> Option<Div> {
    if rows.is_empty() {
        return None;
    }
    let open =
        move |view: &mut ChatView, _: &ClickEvent, _: &mut Window, cx: &mut Context<ChatView>| {
            view.open_settings(Some(part), cx)
        };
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
        .in_tab_order(theme)
        .on_click(cx.listener(open))
        .child(
            svg()
                .path(icon)
                .flex_none()
                .size(px(13.))
                .text_color(theme.muted),
        )
        .child(heading);
    let rows = rows.into_iter().enumerate().map(|(n, row)| {
        div()
            .id(SharedString::from(format!("{id}-{n}")))
            .debug_selector(move || format!("{id}-{n}"))
            .px(px(PAD))
            .py(px(4.))
            .rounded(px(MD))
            .cursor_pointer()
            .text_size(px(SMALL.0))
            .line_height(px(SMALL.1))
            .hover(|row| row.bg(theme.bubble))
            .in_tab_order(theme)
            .on_click(cx.listener(open))
            .child(row)
    });
    Some(div().flex().flex_col().child(title).children(rows))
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
