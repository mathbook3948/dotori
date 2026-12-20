//! The chat window's drawer: the routines that run next, the facts dotori remembered lately, the
//! skills it kept and the way to the settings, on a sheet the menu button slides in from the
//! window's left edge. Each part's heading opens that part's own page, so a part with nothing in
//! it still shows its heading, with a line under it that says it holds nothing yet, and each row
//! opens its own thing on that page.

use std::sync::Arc;

use dotori_connectors::channel::app::Keeping;
use dotori_core::clock::now_ms;
use dotori_link::window as link;
use dotori_link::window::FactPage;
use dotori_link::window::Glance;
use dotori_link::window::MemoryList;
use dotori_link::window::RoutineList;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;
use dotori_link::window::SkillList;
use dotori_link::window::SkillPage;
use dotori_link::window::UsageReport;
use dotori_link::window::UsageSpan;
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
use crate::settings::pages::Pages;
use crate::skills::Skills;
use crate::usage::Usage;
use crate::window::chat::ChatView;
use crate::window::chrome::Frame;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHEVRON_RIGHT_ICON;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::MENU_ICON;
use crate::window::icons::NOTEBOOK_ICON;
use crate::window::icons::SETTINGS_ICON;
use crate::window::icons::SKILL_ICON;
use crate::window::kept::Kept;
use crate::window::kept::Opening;
use crate::window::line::line;
use crate::window::memory;
use crate::window::parts::inked_icon_button;
use crate::window::parts::prose;
use crate::window::routines;
use crate::window::routines::coming_day;
use crate::window::routines::next_at;
use crate::window::settings;
use crate::window::skills as skills_page;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::DRAWER;
use crate::window::wheel::Wheels;
use crate::window::when::day_name;
use crate::words::words;
use gpui::px;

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

/// A routine as the drawer lists it: the file stem it is kept under, its name and when it runs
/// next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Coming {
    pub(crate) stem: String,
    pub(crate) name: String,
    pub(crate) at: DateTime,
}

/// A fact as the drawer lists it: its id, its text on one line and the day it was learned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Learned {
    pub(crate) id: String,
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
    usage: Arc<Usage>,
    pages: Pages,
}

impl Keeper {
    pub(crate) fn of(home: &Home, cx: &mut App) -> Self {
        Self::new(
            Routines::of(home),
            memory::shared(home, cx),
            Skills::of(home),
            Usage::of(home),
            Pages::new(home),
        )
    }

    pub(crate) fn new(
        routines: Arc<Routines>,
        memory: Arc<Memory>,
        skills: Arc<Skills>,
        usage: Arc<Usage>,
        pages: Pages,
    ) -> Self {
        Self {
            routines,
            memory,
            skills,
            usage,
            pages,
        }
    }

    /// What the drawer lists, worded for a window on another device.
    pub(crate) fn glance(&self) -> Glance {
        worded(&self.read())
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
                    stem: routine.stem.clone(),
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
                    id: fact.id.clone(),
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

impl Keeping for Keeper {
    fn glance(&self) -> Glance {
        Keeper::glance(self)
    }

    fn routines(&self) -> RoutineList {
        routines::listed(&self.routines, None)
    }

    fn turn_routine(&self, id: &str, on: bool) -> RoutineList {
        let failed = self.routines.set_enabled(id, on, now_ms()).err();
        routines::listed(&self.routines, failed)
    }

    fn remove_routine(&self, id: &str) -> RoutineList {
        let failed = self.routines.remove_key(id, now_ms()).err();
        routines::listed(&self.routines, failed)
    }

    fn skills(&self) -> SkillList {
        skills_page::listed(self.skills.folder(), None)
    }

    fn skill(&self, name: &str) -> Option<SkillPage> {
        skills_page::shown(self.skills.folder(), name)
    }

    fn remove_skill(&self, name: &str, base: &str) -> SkillList {
        let failed = self
            .skills
            .drop_skill(name, base, now_ms())
            .err()
            .map(|refusal| skills_page::not_removed(&refusal));
        skills_page::listed(self.skills.folder(), failed)
    }

    fn memory(&self, query: &str) -> MemoryList {
        memory::listed(&self.memory, query)
    }

    fn fact(&self, id: &str) -> Option<FactPage> {
        memory::shown(&self.memory, id)
    }

    fn usage(&self, span: UsageSpan) -> UsageReport {
        settings::usage_worded(&self.usage, &self.routines.zone(), span)
    }

    fn settings(&self, part: SettingsPart) -> SettingsPage {
        self.pages.page(part)
    }

    fn set_setting(
        &self,
        part: SettingsPart,
        row: &str,
        value: &str,
        was: Option<&str>,
    ) -> SettingsPage {
        self.pages.set(part, row, value, was)
    }
}

fn worded(held: &Held) -> Glance {
    let today = held.today;
    Glance {
        routines: held
            .routines
            .iter()
            .map(|coming| {
                let time = (words().routines.clock_apart)(coming.at.hour(), coming.at.minute());
                link::Coming {
                    name: coming.name.clone(),
                    before: String::from(time.before),
                    time: time.face,
                    after: String::from(time.after),
                    day: (coming.at.date() != today).then(|| coming_day(coming.at.date(), today)),
                }
            })
            .collect(),
        facts: held
            .remembered
            .iter()
            .map(|learned| link::Learned {
                text: learned.text.clone(),
                day: (learned.on != today).then(|| day_name(learned.on, today)),
            })
            .collect(),
        skills: held.skills.clone(),
    }
}

/// The drawer: what dotori holds, then the way to the settings, on a `surface` sheet that slides
/// in from the window's left edge over a `scrim`, `shown` of the way out. A press on the scrim or
/// Escape closes it.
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
        let row = div()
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
            );
        (row, Opening::Routine(coming.stem.clone()))
    });
    let remembered = held.remembered.iter().map(|learned| {
        let day = (learned.on != today).then(|| day_name(learned.on, today));
        let row = div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                prose(&cut_at_word(&learned.text, FACT_CHARS))
                    .max_h(px(4. * SMALL.1))
                    .overflow_hidden(),
            )
            .children(day.map(|day| quiet(day, theme)));
        (row, Opening::Fact(learned.id.clone()))
    });
    let known = held.skills.iter().map(|name| {
        (
            div().min_w_0().child(line(name.clone())),
            Opening::Skill(name.clone()),
        )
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
        .child(
            svg()
                .path(SETTINGS_ICON)
                .flex_none()
                .size(px(13.))
                .text_color(theme.muted),
        )
        .child(words().common.settings)
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, window, cx| view.open_settings(None, window, cx)));
    let sheet = div()
        .id("side")
        .debug_selector(|| String::from("side"))
        .occlude()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(-DRAWER * (1. - shown)))
        .w(px(DRAWER))
        .flex()
        .flex_col()
        .rounded_tr(px(XL))
        .rounded_br(px(XL))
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
        .child(frame.bare().strip(theme, div(), div()))
        .child(
            wheels
                .scroller("side-parts")
                .flex_1()
                .min_h_0()
                .px(px(PAD))
                .child(div().flex().flex_col().gap(px(GAP)).children(sections)),
        )
        .child(div().p(px(PAD)).child(settings));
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

/// The button that opens the drawer: an icon button whose icon is in `text`, so it reads as the
/// window's one way to what dotori holds.
pub(crate) fn menu_button(theme: &Theme, cx: &mut Context<ChatView>) -> impl IntoElement {
    inked_icon_button("menu", MENU_ICON, words().chat.menu, theme.text, theme)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, window, cx| view.open_drawer(window, cx)))
}

fn quiet(day: String, theme: &Theme) -> Div {
    div().text_xs().text_color(theme.muted).child(line(day))
}

fn section(
    theme: &Theme,
    (id, icon, heading): (&'static str, &'static str, &'static str),
    page: Kept,
    empty: &'static str,
    rows: Vec<(Div, Opening)>,
    cx: &mut Context<ChatView>,
) -> Div {
    let open = |opening: Opening| {
        move |view: &mut ChatView,
              _: &ClickEvent,
              window: &mut Window,
              cx: &mut Context<ChatView>| { view.open_kept(opening.clone(), window, cx) }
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
        )
        .in_tab_order(theme)
        .on_click(cx.listener(open(Opening::Page(page))));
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
    let rows = rows.into_iter().enumerate().map(|(n, (row, opening))| {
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
            .child(row)
            .in_tab_order(theme)
            .on_click(cx.listener(open(opening)))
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
