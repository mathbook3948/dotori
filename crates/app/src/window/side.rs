//! The side panel of the chat window: what dotori holds for the owner, the sub-sessions at work,
//! the routines that run next and the facts it remembered lately. It shows only where the
//! window is wide enough that it takes no width from the conversation, and says nothing for a
//! part with nothing in it.

use std::sync::Arc;

use dotori_memory::Memory;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::Pixels;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use jiff::Timestamp;

use crate::home::Home;
use crate::routines::Routines;
use crate::window::chat::ChatView;
use crate::window::chat::EDGE;
use crate::window::chat::TOP_GAP;
use crate::window::chrome::TOP_HEIGHT;
use crate::window::memory;
use crate::window::routines::next_run;
use crate::window::settings::Part;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
use crate::window::tokens::SIDEBAR;
use crate::window::when::day_name;
use crate::words::words;

const LISTED: usize = 3;
const SM: f32 = 8.;
const RIGHT: f32 = EDGE / 2.;
const INNER: f32 = SIDEBAR - EDGE - RIGHT;
const SMALL: (f32, f32) = (13., 18.);

/// Whether a window `width` wide holds the panel and a whole conversation column with its edges.
pub(crate) fn fits(width: Pixels) -> bool {
    width >= px(SIDEBAR + COLUMN + 2. * EDGE)
}

/// A row of the panel: a title over one line that carries its fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) title: String,
    pub(crate) caption: Option<String>,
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
                let title = routine.meta.name.clone();
                Some((
                    at,
                    Row {
                        title,
                        caption: next_run(routine, &zone, now),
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
                caption: Timestamp::from_millisecond(fact.created_ms)
                    .ok()
                    .map(|at| day_name(at.to_zoned_datetime(zone.clone()).date(), today)),
            })
            .collect();
        Held {
            routines: next.into_iter().take(LISTED).map(|(_, row)| row).collect(),
            remembered,
        }
    }
}

impl Held {
    fn nothing(&self, handed: &[String]) -> bool {
        handed.is_empty() && self.routines.is_empty() && self.remembered.is_empty()
    }
}

/// The panel, or nothing when there is nothing to say.
pub(crate) fn panel(
    held: &Held,
    handed: &[String],
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> Option<Stateful<Div>> {
    if held.nothing(handed) {
        return None;
    }
    let all = &words().chat;
    let working: Vec<Row> = handed
        .iter()
        .map(|title| Row {
            title: title.clone(),
            caption: Some(String::from(all.side_working)),
        })
        .collect();
    let sections = [
        section(
            theme,
            "side-handed",
            all.side_handed_off,
            None,
            &working,
            cx,
        ),
        section(
            theme,
            "side-routines",
            all.side_routines,
            Some(Part::Routines),
            &held.routines,
            cx,
        ),
        section(
            theme,
            "side-memory",
            all.side_remembered,
            Some(Part::Memory),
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
            .gap(px(EDGE))
            .pl(px(EDGE))
            .pr(px(RIGHT))
            .pt(px(TOP_HEIGHT + TOP_GAP))
            .pb(px(EDGE))
            .overflow_y_scroll()
            .children(sections.into_iter().flatten()),
    )
}

fn section(
    theme: &Theme,
    id: &'static str,
    heading: &'static str,
    part: Option<Part>,
    rows: &[Row],
    cx: &mut Context<ChatView>,
) -> Option<Div> {
    if rows.is_empty() {
        return None;
    }
    let title = div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .pb(px(SM))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted)
        .child(heading)
        .when_some(part, |title, part| {
            title
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, _, cx| view.open_settings(Some(part), cx)))
        });
    let mut list = div().flex().flex_col().child(title);
    for (n, row) in rows.iter().enumerate() {
        if n > 0 {
            list = list.child(div().h(px(1.)).bg(theme.line));
        }
        list = list.child(
            div()
                .id(SharedString::from(format!("{id}-{n}")))
                .debug_selector(move || format!("{id}-{n}"))
                .flex()
                .flex_col()
                .w(px(INNER))
                .py(px(SM))
                .child(
                    div()
                        .w(px(INNER))
                        .truncate()
                        .text_size(px(SMALL.0))
                        .line_height(px(SMALL.1))
                        .child(row.title.clone()),
                )
                .children(row.caption.as_ref().map(|caption| {
                    div()
                        .w(px(INNER))
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(caption.clone())
                })),
        );
    }
    Some(list)
}

#[cfg(test)]
#[path = "side.test.rs"]
mod tests;
