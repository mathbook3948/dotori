//! The chat window's drawer: the routines that run next, the facts dotori remembered lately, the
//! skills it kept and the way to the settings, on a sheet the menu button slides in from the
//! window's left edge. Each part's heading opens that part's own page, so a part with nothing in
//! it still shows its heading, with a line under it that says it holds nothing yet.

use std::sync::Arc;

use dotori_mcp::skills;
use dotori_memory::Memory;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::FocusHandle;
use gpui::FontWeight;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::svg;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::civil::DateTime;

use crate::home::Home;
use crate::routines::Routines;
use crate::skills::Skills;
use crate::window::chat::ChatView;
use crate::window::chrome::Frame;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::kept::Kept;
use crate::window::line::line;
use crate::window::memory;
use crate::window::parts::CHEVRON_RIGHT_ICON;
use crate::window::parts::CLOCK_ICON;
use crate::window::parts::ICON_BUTTON_ICON;
use crate::window::parts::MENU_ICON;
use crate::window::parts::NOTEBOOK_ICON;
use crate::window::parts::SETTINGS_ICON;
use crate::window::parts::SKILL_ICON;
use crate::window::parts::prose;
use crate::window::parts::tip;
use crate::window::routines::coming_day;
use crate::window::routines::next_at;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::DRAWER;
use crate::window::wheel::Wheels;
use crate::window::when::day_name;
use crate::window::zoom::pt;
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
const MENU: f32 = 32.;

/// A routine as the drawer lists it: its name and when it runs next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Coming {
    pub(crate) name: String,
    pub(crate) at: DateTime,
}

/// A fact as the drawer lists it: its text on one line and the day it was learned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Learned {
    pub(crate) text: String,
    pub(crate) on: Date,
}

/// What the routines and the memory hold, as the drawer lists it, read on `today`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) today: Date,
    pub(crate) routines: Vec<Coming>,
    pub(crate) remembered: Vec<Learned>,
    /// The names of the skills that changed last, newest first.
    pub(crate) skills: Vec<String>,
}

/// Reads what the drawer lists. It holds the memory it reads, so a read only asks it.
#[derive(Clone)]
pub(crate) struct Keeper {
    routines: Arc<Routines>,
    memory: Arc<Memory>,
    skills: Arc<Skills>,
}

impl Keeper {
    pub(crate) fn of(home: &Home, cx: &mut App) -> Self {
        Self {
            routines: Routines::of(home),
            memory: memory::shared(home, cx),
            skills: Skills::of(home),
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
        let changed = self.skills.changed_ms().unwrap_or_default();
        let mut found = skills::list(self.skills.folder()).skills;
        found.sort_by_key(|skill| {
            (
                std::cmp::Reverse(changed.get(&skill.name).copied().unwrap_or(0)),
                skill.name.clone(),
            )
        });
        Held {
            today: now.to_zoned_datetime(zone).date(),
            routines,
            remembered,
            skills: found
                .iter()
                .take(SKILLS)
                .map(|skill| skill.name.clone())
                .collect(),
        }
    }
}

/// The drawer: what dotori holds, then the way to the settings, on a `surface` sheet that slides
/// in from the window's left edge over a `scrim`, `shown` of the way out. Its own strip carries
/// the menu button where the window's strip does, so the button stays put while it opens. A press
/// on the scrim, the menu button or Escape closes it.
pub(crate) fn drawer(
    held: &Held,
    wheels: &Wheels,
    theme: &Theme,
    frame: Frame,
    shown: f32,
    focus: &FocusHandle,
    cx: &mut Context<ChatView>,
) -> Div {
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
            .gap(pt(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        prose(&coming.name)
                            .max_h(pt(2. * SMALL.1))
                            .overflow_hidden(),
                    )
                    .children(day.map(|day| quiet(day, theme))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_baseline()
                    .h(pt(SMALL.1))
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
                    .max_h(pt(4. * SMALL.1))
                    .overflow_hidden(),
            )
            .children(day.map(|day| quiet(day, theme)))
    });
    let known = held
        .skills
        .iter()
        .map(|name| div().min_w_0().child(line(name.clone())));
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
        .gap(pt(6.))
        .px(pt(PAD))
        .py(pt(6.))
        .rounded(pt(MD))
        .cursor_pointer()
        .text_size(pt(SMALL.0))
        .line_height(pt(SMALL.1))
        .hover(|row| row.bg(theme.bubble))
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, window, cx| view.open_settings(None, window, cx)))
        .child(
            svg()
                .path(SETTINGS_ICON)
                .flex_none()
                .size(pt(13.))
                .text_color(theme.muted),
        )
        .child(words().common.settings);
    let sheet = div()
        .id("side")
        .debug_selector(|| String::from("side"))
        .occlude()
        .absolute()
        .top_0()
        .bottom_0()
        .left(pt(-DRAWER * (1. - shown)))
        .w(pt(DRAWER))
        .flex()
        .flex_col()
        .rounded_tr(pt(XL))
        .rounded_br(pt(XL))
        .bg(theme.surface)
        .lifted(theme)
        .track_focus(focus)
        .holds_tabs(focus)
        .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.shut_drawer(cx);
                cx.stop_propagation();
            }
        }))
        .child(
            frame
                .bare()
                .leading()
                .strip(theme, menu_button("menu-shut", theme, cx), div()),
        )
        .child(
            wheels
                .scroller("side-parts")
                .flex_1()
                .min_h_0()
                .px(pt(PAD))
                .child(div().flex().flex_col().gap(pt(GAP)).children(sections)),
        )
        .child(div().p(pt(PAD)).child(settings));
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("side-scrim")
                .debug_selector(|| String::from("side-scrim"))
                .occlude()
                .absolute()
                .inset_0()
                .bg(theme.scrim)
                .opacity(shown)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, _, cx| view.shut_drawer(cx)),
                ),
        )
        .child(sheet)
}

/// The round button that opens the drawer and, on the drawer, closes it again: a `bubble` disc
/// with the icon in `text`, so it reads as the window's one way to what dotori holds.
pub(crate) fn menu_button(
    id: &'static str,
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> impl IntoElement {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(MENU))
        .rounded_full()
        .bg(theme.bubble)
        .cursor_pointer()
        .hover(|button| button.opacity(0.9))
        .tooltip(tip(vec![SharedString::new_static(words().chat.menu)]))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, window, cx| view.turn_drawer(window, cx)))
        .child(
            svg()
                .path(MENU_ICON)
                .size(pt(ICON_BUTTON_ICON))
                .text_color(theme.text),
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
        .gap(pt(6.))
        .px(pt(PAD))
        .py(pt(4.))
        .rounded(pt(MD))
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
                .size(pt(13.))
                .text_color(theme.muted),
        )
        .child(div().flex_1().min_w_0().child(heading))
        .child(
            svg()
                .path(CHEVRON_RIGHT_ICON)
                .flex_none()
                .size(pt(12.))
                .text_color(theme.muted),
        );
    let nothing = rows.is_empty().then(|| {
        div()
            .debug_selector(move || format!("{id}-empty"))
            .px(pt(PAD))
            .py(pt(EMPTY_PAD))
            .text_size(pt(SMALL.0))
            .line_height(pt(SMALL.1))
            .text_color(theme.muted)
            .child(empty)
    });
    let rows = rows.into_iter().enumerate().map(|(n, row)| {
        div()
            .id(SharedString::from(format!("{id}-{n}")))
            .debug_selector(move || format!("{id}-{n}"))
            .px(pt(PAD))
            .py(pt(4.))
            .rounded(pt(MD))
            .cursor_pointer()
            .text_size(pt(SMALL.0))
            .line_height(pt(SMALL.1))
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
