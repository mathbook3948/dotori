use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use gpui::Context;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::routines::Deliver;
use crate::routines::Listing;
use crate::routines::Routine;
use crate::routines::Routines;
use crate::window::focus::TabStopExt;
use crate::window::parts::BUBBLE_ICON;
use crate::window::parts::CLOCK_ICON;
use crate::window::parts::channel_icon;
use crate::window::parts::empty_state;
use crate::window::parts::prose;
use crate::window::settings::switch;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::words;

const REFRESH: Duration = Duration::from_secs(5);
const SWITCH: f32 = 44.;

/// The routines page: what dotori does at set times, where each sends
/// its results, and a way to pause or remove each.
pub(crate) struct RoutinesView {
    routines: Arc<Routines>,
    shown: Listing,
    zone: TimeZone,
    failed: Option<String>,
    flips: HashMap<String, usize>,
    _refresh: Task<()>,
}

impl RoutinesView {
    pub(crate) fn new(home: &Home, cx: &mut Context<Self>) -> Self {
        let refresh = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                if view.update(cx, |view, cx| view.reload(cx)).is_err() {
                    return;
                }
            }
        });
        let routines = Routines::of(home);
        Self {
            shown: routines.list().unwrap_or_default(),
            zone: routines.zone(),
            routines,
            failed: None,
            flips: HashMap::new(),
            _refresh: refresh,
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let shown = self.routines.list().unwrap_or_default();
        let zone = self.routines.zone();
        if shown != self.shown || zone != self.zone {
            self.shown = shown;
            self.zone = zone;
            cx.notify();
        }
    }

    fn remove(&mut self, key: &str, cx: &mut Context<Self>) {
        self.failed = self.routines.remove_key(key, now_ms()).err();
        self.reload(cx);
        cx.notify();
    }

    fn turn(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        *self.flips.entry(key.to_owned()).or_default() += 1;
        self.failed = self.routines.set_enabled(key, on, now_ms()).err();
        self.reload(cx);
        cx.notify();
    }

    fn list(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = &words().routines;
        let rows: Vec<Row> = self
            .shown
            .routines
            .iter()
            .map(|routine| self.row(routine, theme, cx))
            .collect();
        let mut list = div().flex().flex_col();
        if !rows.is_empty() {
            list = list.child(table(
                theme,
                &[
                    Column {
                        name: strings.routine_column,
                        width: Width::Share(0.45),
                    },
                    Column {
                        name: strings.next_column,
                        width: Width::Rest,
                    },
                    Column {
                        name: strings.on_column,
                        width: Width::Fixed(SWITCH),
                    },
                ],
                rows,
            ));
        }
        for broken in &self.shown.broken {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .mt_2()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(theme.danger_soft)
                    .text_xs()
                    .child(
                        div()
                            .text_color(theme.danger)
                            .font_weight(FontWeight::MEDIUM)
                            .child((strings.broken)(&broken.stem)),
                    )
                    .child(div().text_color(theme.muted).child(prose(&broken.error))),
            );
        }
        list
    }

    fn row(&self, routine: &Routine, theme: &Theme, cx: &mut Context<Self>) -> Row {
        let strings = &words().routines;
        let key = routine.stem.clone();
        let on = routine.meta.enabled;
        let sent = channel_icon(routine.meta.deliver_to.name());
        let mark = sent.unwrap_or(BUBBLE_ICON);
        let schedule = routine.meta.schedule.said();
        let under = match sent {
            Some(_) => format!(
                "{schedule}, {}",
                (strings.sent_to)(brand(routine.meta.deliver_to))
            ),
            None => schedule,
        };
        let next = next_run(routine, &self.zone, Timestamp::now())
            .filter(|_| on && !routine.meta.schedule.once())
            .unwrap_or_default();
        let next = if routine.checks {
            table::stacked(theme, &next, strings.checks)
        } else {
            table::said(next, theme.text)
        };
        let error = routine
            .run
            .error
            .clone()
            .filter(|_| routine.checks)
            .map(|error| {
                div()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(prose(&(strings.check_failed)(&error)))
                    .into_any_element()
            });
        let remove = table::remove(
            theme,
            SharedString::from(format!("routine-remove-{key}")),
            strings.remove,
        )
        .in_tab_order(theme)
        .on_click(cx.listener({
            let key = key.clone();
            move |view, _, _, cx| view.remove(&key, cx)
        }));
        let turn = switch(
            theme,
            format!("routine-switch-{key}"),
            on,
            self.flips.get(&key).copied(),
        )
        .in_tab_order(theme)
        .on_click(cx.listener({
            let key = key.clone();
            move |view, _, _, cx| view.turn(&key, !on, cx)
        }));
        Row::new(
            format!("routine-{key}"),
            vec![
                table::named(theme, &Mark::Icon(mark), &routine.meta.name, &under),
                next,
                turn.into_any_element(),
            ],
        )
        .removed_by(remove)
        .below(error)
    }
}

fn next_run(routine: &Routine, zone: &TimeZone, now: Timestamp) -> Option<String> {
    let at = next_at(routine, zone, now)?;
    let today = now.to_zoned_datetime(zone.clone()).date();
    Some(format!(
        "{} {}",
        coming_day(at.date(), today),
        (words().routines.clock)(at.hour(), at.minute())
    ))
}

/// When `routine` runs next, read in `zone`.
pub(crate) fn next_at(routine: &Routine, zone: &TimeZone, now: Timestamp) -> Option<DateTime> {
    let next = routine.next(zone, now)?;
    Some(
        Timestamp::from_millisecond(next)
            .ok()?
            .to_zoned_datetime(zone.clone())
            .datetime(),
    )
}

/// The day of a coming run as the owner reads it: today, tomorrow, a short date, or the whole
/// date in another year.
pub(crate) fn coming_day(day: Date, today: Date) -> String {
    let strings = &words().routines;
    if day == today {
        String::from(strings.today)
    } else if today.tomorrow().is_ok_and(|tomorrow| tomorrow == day) {
        String::from(strings.tomorrow)
    } else if day.year() == today.year() {
        (strings.short_day)(day)
    } else {
        format!("{}.{:02}.{:02}", day.year(), day.month(), day.day())
    }
}

/// The name a connection goes by, as its own mark spells it.
pub(crate) fn brand(deliver: Deliver) -> &'static str {
    match deliver {
        Deliver::Chat => words().chat.routine_channel,
        Deliver::Telegram => "Telegram",
        Deliver::Discord => "Discord",
        Deliver::Slack => "Slack",
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

impl Render for RoutinesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let strings = &words().routines;
        let failed = self.failed.clone().map(|failed| {
            div()
                .debug_selector(|| String::from("routines-failed"))
                .px_3()
                .py_1p5()
                .rounded_lg()
                .bg(theme.danger_soft)
                .text_color(theme.danger)
                .text_xs()
                .child(prose(&failed))
        });
        let shown = if self.shown.routines.is_empty() && self.shown.broken.is_empty() {
            empty_state(&theme, CLOCK_ICON, strings.empty, strings.empty_hint)
                .debug_selector(|| String::from("routines-empty"))
                .into_any_element()
        } else {
            self.list(&theme, cx).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(shown)
            .children(failed)
    }
}

#[cfg(test)]
#[path = "routines.test.rs"]
mod tests;
