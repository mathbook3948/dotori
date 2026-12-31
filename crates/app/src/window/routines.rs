use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::clock::now_ms;
use gpui::Context;
use gpui::FontWeight;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::routines::Listing;
use crate::routines::Routine;
use crate::routines::Routines;
use crate::window::focus::TabStopExt;
use crate::window::icons::BUBBLE_ICON;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::channel_icon;
use crate::window::modal::Modal;
use crate::window::parts::empty_state;
use crate::window::parts::prose;
use crate::window::removal::Asks;
use crate::window::settings::switch;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::window::wheel::brought_into_view;
use crate::worded::routines::failed;
use crate::worded::routines::sent;
use crate::worded::routines::shown_next;
use crate::worded::routines::under;
use crate::words::words;

const REFRESH: Duration = Duration::from_secs(5);
const SWITCH: f32 = 44.;

/// The routines page: what dotori does at set times, when, where each sends its results, and a
/// way to pause or remove each.
pub(crate) struct RoutinesView {
    routines: Arc<Routines>,
    page: ScrollHandle,
    sought: Option<String>,
    bring: Rc<Cell<bool>>,
    shown: Listing,
    zone: TimeZone,
    failed: Option<String>,
    flips: HashMap<String, usize>,
    pub(super) ask: Option<Modal>,
    _refresh: Task<()>,
}

impl Asks for RoutinesView {
    fn question(&mut self) -> &mut Option<Modal> {
        &mut self.ask
    }
}

impl RoutinesView {
    /// The page, inside a card that scrolls it with `page`.
    pub(crate) fn new(home: &Home, page: ScrollHandle, cx: &mut Context<Self>) -> Self {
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
            page,
            sought: None,
            bring: Rc::new(Cell::new(false)),
            failed: None,
            flips: HashMap::new(),
            ask: None,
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

    /// Marks the routine kept under `key` and brings it into view, for one asked for from outside
    /// the page, or marks none.
    pub(crate) fn reveal(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        self.bring.set(key.is_some());
        self.sought = key;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn sought(&self) -> Option<&str> {
        self.sought.as_deref()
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
                    .child(div().text_color(theme.muted).child(strings.broken_hint)),
            );
        }
        list
    }

    fn row(&self, routine: &Routine, theme: &Theme, cx: &mut Context<Self>) -> Row {
        let key = routine.stem.clone();
        let on = routine.meta.enabled;
        let mark = channel_icon(routine.meta.deliver_to.name()).unwrap_or(BUBBLE_ICON);
        let next = match (
            shown_next(routine, &self.zone, Timestamp::now()),
            sent(routine),
        ) {
            (Some(next), _) => table::stacked(theme, &next, &under(routine)),
            (None, Some(sent)) => table::stacked(theme, &routine.meta.schedule.said(), &sent),
            (None, None) => table::said(routine.meta.schedule.said(), theme.text),
        };
        let error = failed(routine).map(|failed| {
            div()
                .text_xs()
                .text_color(theme.danger)
                .child(prose(failed))
                .into_any_element()
        });
        let remove = table::remove(
            theme,
            SharedString::from(format!("routine-remove-{key}")),
            &words().removals.routine,
            routine.meta.name.clone(),
            cx,
            {
                let key = key.clone();
                move |view: &mut Self, cx| view.remove(&key, cx)
            },
        );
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
        let row = Row::new(
            format!("routine-{key}"),
            vec![
                table::named(
                    theme,
                    &Mark::Icon(mark),
                    &routine.meta.name,
                    routine.meta.description.as_str(),
                ),
                next,
                turn.into_any_element(),
            ],
        )
        .removed_by(remove)
        .below(error);
        match &self.sought {
            Some(sought) if *sought == key => {
                row.sought(brought_into_view(&self.page, Rc::clone(&self.bring)))
            }
            _ => row,
        }
    }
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
