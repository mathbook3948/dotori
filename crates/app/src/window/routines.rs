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
use gpui::px;
use gpui::svg;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::routines::Deliver;
use crate::routines::Listing;
use crate::routines::Routine;
use crate::routines::Routines;
use crate::window::parts::CLOCK_ICON;
use crate::window::parts::channel_icon;
use crate::window::parts::link_line;
use crate::window::parts::prose;
use crate::window::settings::GoTo;
use crate::window::settings::Part;
use crate::window::theme::Theme;
use crate::words::words;

const REFRESH: Duration = Duration::from_secs(5);
const PILL: f32 = 84.;

impl gpui::EventEmitter<GoTo> for RoutinesView {}

/// The routines card in the settings window: what dotori does at set times, where each sends
/// its results, and a way to pause or remove each.
pub(crate) struct RoutinesView {
    routines: Arc<Routines>,
    shown: Listing,
    zone: TimeZone,
    failed: Option<String>,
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
        self.failed = self.routines.set_enabled(key, on, now_ms()).err();
        self.reload(cx);
        cx.notify();
    }

    fn row(&self, routine: &Routine, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = &words().routines;
        let key = routine.key.clone();
        let on = routine.meta.enabled;
        let (day, clock) = self.next(routine);
        let delivered = match routine.meta.deliver_to {
            Deliver::Chat => (None, String::from(strings.in_chat)),
            other => (channel_icon(other.name()), (strings.sent_to)(brand(other))),
        };
        let mut marks = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .text_xs()
            .text_color(theme.muted)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(
                        delivered
                            .0
                            .map(|icon| svg().path(icon).size(px(12.)).text_color(theme.muted)),
                    )
                    .child(delivered.1),
            );
        if routine.checks {
            marks = marks.child(
                div()
                    .px_1p5()
                    .rounded_sm()
                    .bg(theme.bubble)
                    .child(strings.checks),
            );
        }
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
            });
        let toggle_key = key.clone();
        div()
            .id(SharedString::from(format!("routine-{key}")))
            .flex()
            .items_start()
            .gap_3()
            .px_3()
            .py_2p5()
            .rounded_xl()
            .hover(|row| row.bg(theme.canvas))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(PILL))
                    .py_1()
                    .rounded_lg()
                    .bg(if on { theme.selection } else { theme.bubble })
                    .text_color(if on { theme.text } else { theme.muted })
                    .children(day.map(|day| div().text_xs().child(day)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(clock)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if on { theme.text } else { theme.muted })
                                    .child(routine.meta.name.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px_1p5()
                                    .rounded_sm()
                                    .bg(theme.bubble)
                                    .text_xs()
                                    .text_color(theme.muted)
                                    .child(
                                        svg()
                                            .path(CLOCK_ICON)
                                            .size(px(11.))
                                            .text_color(theme.muted),
                                    )
                                    .child(routine.meta.schedule.said()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(prose(&routine.meta.task)),
                    )
                    .child(marks)
                    .children(error),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id(SharedString::from(format!("routine-turn-{key}")))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_xs()
                            .text_color(theme.muted)
                            .cursor_pointer()
                            .hover(|turn| turn.bg(theme.bubble).text_color(theme.text))
                            .child(if on { strings.pause } else { strings.resume })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.turn(&toggle_key, !on, cx);
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("routine-remove-{key}")))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_xs()
                            .text_color(theme.muted)
                            .cursor_pointer()
                            .hover(|remove| remove.bg(theme.danger_soft).text_color(theme.danger))
                            .child(strings.remove)
                            .on_click(cx.listener(move |view, _, _, cx| view.remove(&key, cx))),
                    ),
            )
    }

    fn next(&self, routine: &Routine) -> (Option<String>, String) {
        let strings = &words().routines;
        let now = Timestamp::now();
        let Some(at) = routine
            .next(&self.zone, now)
            .and_then(|next| Timestamp::from_millisecond(next).ok())
        else {
            return (None, String::from(strings.paused));
        };
        let at = at.to_zoned_datetime(self.zone.clone());
        let today = now.to_zoned_datetime(self.zone.clone()).date();
        let day = if at.date() == today {
            String::from(strings.today)
        } else if today.tomorrow().is_ok_and(|tomorrow| tomorrow == at.date()) {
            String::from(strings.tomorrow)
        } else if at.year() == today.year() {
            (strings.short_day)(at.date())
        } else {
            format!("{}.{:02}.{:02}", at.year(), at.month(), at.day())
        };
        (Some(day), (strings.clock)(at.hour(), at.minute()))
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
        let mut list = div().flex().flex_col().gap_1();
        if self.shown.routines.is_empty() && self.shown.broken.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .py_4()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(strings.empty)
                    .child(strings.empty_ask),
            );
        }
        let routines = self.shown.routines.clone();
        for routine in &routines {
            list = list.child(self.row(routine, &theme, cx));
        }
        for broken in &self.shown.broken {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(theme.danger_soft)
                    .text_xs()
                    .child(
                        div()
                            .text_color(theme.danger)
                            .font_weight(FontWeight::MEDIUM)
                            .child((strings.broken)(&broken.key)),
                    )
                    .child(div().text_color(theme.muted).child(prose(&broken.error))),
            );
        }
        let failed = self.failed.clone().map(|failed| {
            div()
                .px_3()
                .py_1p5()
                .rounded_lg()
                .bg(theme.danger_soft)
                .text_color(theme.danger)
                .text_xs()
                .child(prose(&failed))
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child((strings.caption)()),
                    )
                    .child(link_line(
                        &theme,
                        "zone-general",
                        strings.zone_moved,
                        cx.listener(|_, _, _, cx| cx.emit(GoTo(Part::Zone))),
                    )),
            )
            .child(list)
            .children(failed)
    }
}
