//! The side panel of the chat window: the routines that run next, the facts dotori remembered
//! lately and the way to the settings, on a card floating at the window's top right, in the
//! margin the conversation leaves at the window's center. It shows only where that margin holds
//! it. Each part's heading opens that part's own page, so a part with nothing in it still shows
//! its heading, with a line under it that says it holds nothing yet.

use std::path::PathBuf;
use std::sync::Arc;

use dotori_mcp::skills;
use dotori_memory::Memory;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::Pixels;
use gpui::SharedString;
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
use crate::window::chrome::Frame;
use crate::window::chrome::TOP_HEIGHT;
use crate::window::focus::TabStopExt;
use crate::window::kept::Kept;
use crate::window::line::line;
use crate::window::memory;
use crate::window::parts::CHEVRON_RIGHT_ICON;
use crate::window::parts::CLOCK_ICON;
use crate::window::parts::NOTEBOOK_ICON;
use crate::window::parts::SETTINGS_ICON;
use crate::window::parts::SKILL_ICON;
use crate::window::parts::prose;
use crate::window::routines::coming_day;
use crate::window::routines::next_at;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::COLUMN;
use crate::window::tokens::SIDEBAR;
use crate::window::when::day_name;
use crate::words::words;

const LISTED: usize = 3;
const FACTS: usize = 2;
const SKILLS: usize = 3;
const SMALL: (f32, f32) = (13., 18.);
const GAP: f32 = 8.;
const PAD: f32 = 8.;
const EMPTY_PAD: f32 = 12.;
const MD: f32 = 8.;
const XL: f32 = 16.;
const FACT_CHARS: usize = 30;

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
    /// What the newest skills do, each in one line.
    pub(crate) skills: Vec<String>,
}

/// Reads what the panel lists. It holds the memory it reads, so a read only asks it.
#[derive(Clone)]
pub(crate) struct Keeper {
    routines: Arc<Routines>,
    memory: Arc<Memory>,
    skills: PathBuf,
}

impl Keeper {
    pub(crate) fn of(home: &Home, cx: &mut App) -> Self {
        Self {
            routines: Routines::of(home),
            memory: memory::shared(home, cx),
            skills: home.skill_files(),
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
        let mut found = skills::list(&self.skills).skills;
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Held {
            today: now.to_zoned_datetime(zone).date(),
            routines,
            remembered,
            skills: found
                .iter()
                .take(SKILLS)
                .map(|skill| first_sentence(&skill.summary()))
                .collect(),
        }
    }
}

/// Whether a window `width` wide holds a whole conversation column at its center and the panel,
/// with its edges, in the margin on each side, so the panel never moves the column off center.
pub(crate) fn fits(width: Pixels) -> bool {
    width >= px(COLUMN + 2. * (SIDEBAR + 2. * EDGE))
}

/// The panel: what dotori holds, then the way to the settings. It sits below the strip where
/// the strip has window buttons at the top right, and as far from the top as from the right
/// where it has none.
pub(crate) fn panel(held: &Held, theme: &Theme, frame: Frame, cx: &mut Context<ChatView>) -> Div {
    let all = &words().chat;
    let today = held.today;
    let routines = held.routines.iter().map(|coming| {
        let time = (words().routines.clock_apart)(coming.at.hour(), coming.at.minute());
        let half = |half: &'static str| {
            (!half.is_empty()).then(|| div().text_xs().text_color(theme.muted).child(half))
        };
        let day = (coming.at.date() != today).then(|| coming_day(coming.at.date(), today));
        div()
            .flex()
            .items_start()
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
                    .flex_none()
                    .items_baseline()
                    .h(px(SMALL.1))
                    .gap_1()
                    .children(half(time.before))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(time.face))
                    .children(half(time.after)),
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
    let known = held.skills.iter().map(|summary| {
        prose(&cut_at_word(summary, FACT_CHARS))
            .max_h(px(2. * SMALL.1))
            .overflow_hidden()
    });
    let sections = [
        section(
            theme,
            ("side-routines", CLOCK_ICON, all.side_routines),
            Kept::Routines,
            words().routines.empty,
            routines.collect(),
            cx,
        ),
        section(
            theme,
            ("side-memory", NOTEBOOK_ICON, all.side_remembered),
            Kept::Memory,
            words().memory.empty,
            remembered.collect(),
            cx,
        ),
        section(
            theme,
            ("side-skills", SKILL_ICON, all.side_skills),
            Kept::Skills,
            words().skills.empty,
            known.collect(),
            cx,
        ),
    ];
    let settings = div()
        .id("side-settings")
        .debug_selector(|| String::from("side-settings"))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(PAD))
        .py(px(6.))
        .rounded(px(MD))
        .cursor_pointer()
        .text_size(px(SMALL.0))
        .line_height(px(SMALL.1))
        .hover(|row| row.bg(theme.bubble))
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, window, cx| view.open_settings(None, window, cx)))
        .child(
            svg()
                .path(SETTINGS_ICON)
                .flex_none()
                .size(px(13.))
                .text_color(theme.muted),
        )
        .child(words().common.settings);
    div()
        .absolute()
        .top(px(if frame.buttons_at_top_right() {
            TOP_HEIGHT + TOP_GAP
        } else {
            EDGE
        }))
        .right(px(EDGE))
        .bottom(px(EDGE))
        .w(px(SIDEBAR))
        .flex()
        .flex_col()
        .child(
            div()
                .id("side")
                .debug_selector(|| String::from("side"))
                .occlude()
                .flex_none()
                .max_h_full()
                .flex()
                .flex_col()
                .gap(px(GAP))
                .p(px(PAD))
                .rounded(px(XL))
                .card(theme)
                .child(
                    div()
                        .id("side-parts")
                        .flex_shrink()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(GAP))
                        .overflow_y_scroll()
                        .children(sections),
                )
                .child(settings),
        )
}

fn quiet(day: String, theme: &Theme) -> Div {
    div().text_xs().text_color(theme.muted).child(line(day))
}

fn section(
    theme: &Theme,
    (id, icon, heading): (&'static str, &'static str, &'static str),
    page: Kept,
    empty: &'static str,
    rows: Vec<Div>,
    cx: &mut Context<ChatView>,
) -> Div {
    let open =
        move |view: &mut ChatView,
              _: &ClickEvent,
              window: &mut Window,
              cx: &mut Context<ChatView>| { view.open_kept(page, window, cx) };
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
        .child(div().flex_1().min_w_0().child(heading))
        .child(
            svg()
                .path(CHEVRON_RIGHT_ICON)
                .flex_none()
                .size(px(12.))
                .text_color(theme.muted),
        );
    let nothing = rows.is_empty().then(|| {
        div()
            .debug_selector(move || format!("{id}-empty"))
            .px(px(PAD))
            .py(px(EMPTY_PAD))
            .text_size(px(SMALL.0))
            .line_height(px(SMALL.1))
            .text_color(theme.muted)
            .child(empty)
    });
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
    div()
        .flex()
        .flex_col()
        .child(title)
        .children(nothing)
        .children(rows)
}

fn first_sentence(text: &str) -> String {
    let ends = text
        .char_indices()
        .find(|&(at, char)| char == '.' && text[at + 1..].starts_with(' '));
    match ends {
        Some((at, _)) => text[..=at].to_owned(),
        None => text.to_owned(),
    }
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
