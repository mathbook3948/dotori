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
use gpui::px;
use gpui::svg;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::routines::Deliver;
use crate::routines::Listing;
use crate::routines::Routine;
use crate::routines::Routines;
use crate::window::parts::SCRIPT_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::channel_icon;
use crate::window::parts::link_line;
use crate::window::parts::prose;
use crate::window::parts::tip;
use crate::window::settings::GoTo;
use crate::window::settings::Part;
use crate::window::settings::switch;
use crate::window::theme::Theme;
use crate::words::words;

const REFRESH: Duration = Duration::from_secs(5);
const MARK: f32 = 13.;
const BUTTON: f32 = 28.;
const BUTTON_ICON: f32 = 15.;

impl gpui::EventEmitter<GoTo> for RoutinesView {}

/// The routines card in the settings window: what dotori does at set times, where each sends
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

    fn row(&self, routine: &Routine, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = &words().routines;
        let key = routine.key.clone();
        let on = routine.meta.enabled;
        let group = SharedString::from(format!("routine-{key}"));
        let mark = |id: String, icon: &'static str, said: String| {
            div()
                .id(SharedString::from(id))
                .flex()
                .flex_none()
                .items_center()
                .child(svg().path(icon).size(px(MARK)).text_color(theme.muted))
                .tooltip(tip(vec![SharedString::from(said)]))
        };
        let delivered = channel_icon(routine.meta.deliver_to.name()).map(|icon| {
            mark(
                format!("routine-sent-{key}"),
                icon,
                (strings.sent_to)(brand(routine.meta.deliver_to)),
            )
        });
        let checks = routine.checks.then(|| {
            mark(
                format!("routine-checks-{key}"),
                SCRIPT_ICON,
                String::from(strings.checks),
            )
        });
        let next = self
            .next(routine)
            .filter(|_| on && !routine.meta.schedule.once())
            .map(|when| {
                div()
                    .flex()
                    .flex_none()
                    .gap_1()
                    .child(strings.next)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(when))
            });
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
        let remove = div()
            .id(SharedString::from(format!("routine-remove-{key}")))
            .debug_selector({
                let key = key.clone();
                move || format!("routine-remove-{key}")
            })
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(BUTTON))
            .rounded_md()
            .cursor_pointer()
            .opacity(0.)
            .group_hover(group.clone(), |button| button.opacity(1.))
            .hover(|button| button.bg(theme.danger_soft))
            .child(
                svg()
                    .path(TRASH_ICON)
                    .size(px(BUTTON_ICON))
                    .text_color(theme.muted),
            )
            .tooltip(tip(vec![SharedString::new_static(strings.remove)]))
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
        .on_click(cx.listener(move |view, _, _, cx| view.turn(&key, !on, cx)));
        div()
            .group(group)
            .flex()
            .items_center()
            .gap_3()
            .py_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div().flex().child(
                            div()
                                .id(SharedString::from(format!("routine-name-{}", routine.key)))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if on { theme.text } else { theme.muted })
                                .child(routine.meta.name.clone())
                                .tooltip(tip(vec![SharedString::from(routine.meta.task.clone())])),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x_3()
                            .gap_y_0p5()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(routine.meta.schedule.said())
                            .children(next)
                            .children(delivered)
                            .children(checks),
                    )
                    .children(error),
            )
            .child(remove)
            .child(turn)
    }

    fn next(&self, routine: &Routine) -> Option<String> {
        let strings = &words().routines;
        let now = Timestamp::now();
        let at = routine
            .next(&self.zone, now)
            .and_then(|next| Timestamp::from_millisecond(next).ok())?
            .to_zoned_datetime(self.zone.clone());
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
        Some(format!("{day} {}", (strings.clock)(at.hour(), at.minute())))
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
        let mut list = div().flex().flex_col();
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
        for (n, routine) in routines.iter().enumerate() {
            if n > 0 {
                list = list.child(div().h(px(1.)).bg(theme.line));
            }
            list = list.child(self.row(routine, &theme, cx));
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
