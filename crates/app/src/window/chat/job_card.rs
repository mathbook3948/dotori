//! The card of a job dotori handed to a sub-session: its name and what it does now, folding out
//! to every step it took and the brief it was handed. It shows how the job goes, lets the owner
//! stop a running job, and never asks anything.

use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_link::window::FromWindow;
use dotori_link::window::JobEnd;
use dotori_link::window::JobNow;
use dotori_link::window::JobRan;
use dotori_link::window::ToWindow;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::Rgba;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use jiff::tz::TimeZone;

use super::ChatView;
use crate::identity;
use crate::settings::RunnerKind;
use crate::when;
use crate::when::Ahead;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHEVRON_ICON;
use crate::window::icons::CHEVRON_UP_ICON;
use crate::window::icons::RUNNER_ICON;
use crate::window::icons::STOP_ICON;
use crate::window::icons::agent_icon;
use crate::window::line::line;
use crate::window::parts::Card;
use crate::window::parts::ICON_BUTTON_SIDE;
use crate::window::parts::card;
use crate::window::parts::icon_button;
use crate::window::parts::prose_in;
use crate::window::select::Pen;
use crate::window::theme::Theme;
use crate::words::words;

const TICK: Duration = Duration::from_secs(1);
const PC_WIDTH: f32 = 160.;

/// What a job's card shows: how it goes now, as far as this window heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Going {
    /// Handed out, and not started where it runs yet.
    Waiting,
    Running(JobNow),
    Ended(Option<JobNow>, JobEnd),
}

impl Going {
    fn of(now: Option<&JobNow>, ended: Option<JobEnd>) -> Self {
        match (now, ended) {
            (Some(now), _) if now.ended.is_some() => {
                let end = now.ended.unwrap_or(JobEnd {
                    at: 0,
                    finished: false,
                    stopped: false,
                    limit: None,
                });
                Self::Ended(Some(now.clone()), end)
            }
            (Some(now), Some(end)) if now.started > end.at => Self::Running(now.clone()),
            (now, Some(end)) => Self::Ended(now.cloned(), end),
            (Some(now), None) => Self::Running(now.clone()),
            (None, None) => Self::Waiting,
        }
    }

    fn said(&self, stopping: bool) -> String {
        let chat = &words().chat;
        match self {
            Self::Ended(_, end) => ended(end, now_ms(), &TimeZone::system()),
            Self::Waiting | Self::Running(_) if stopping => String::from(chat.job_stopping),
            Self::Waiting => String::from(chat.job_waiting),
            Self::Running(now) => now
                .steps
                .last()
                .map_or_else(|| String::from(chat.job_started), |step| step.said.clone()),
        }
    }

    fn took(&self, at: i64) -> Option<String> {
        match self {
            Self::Waiting | Self::Ended(None, _) => None,
            Self::Running(now) => Some(clock(at - now.started)),
            Self::Ended(Some(now), end) => Some(clock(end.at - now.started)),
        }
    }

    fn tone(&self, theme: &Theme) -> Rgba {
        match self {
            Self::Ended(_, end) if !end.finished && !end.stopped => theme.danger,
            _ => theme.muted,
        }
    }

    fn stoppable(&self) -> bool {
        matches!(self, Self::Waiting | Self::Running(_))
    }
}

fn ended(end: &JobEnd, now: i64, zone: &TimeZone) -> String {
    let chat = &words().chat;
    if end.finished {
        return String::from(chat.job_finished);
    }
    if end.stopped {
        return String::from(chat.job_stopped);
    }
    let Some(limit) = end.limit else {
        return String::from(chat.job_failed);
    };
    let ahead = limit
        .resets
        .filter(|resets| *resets > now)
        .and_then(|resets| when::ahead(resets, now, zone));
    match ahead {
        Some((Ahead::Today, clock)) => (chat.job_limited_today)(&clock),
        Some((Ahead::Tomorrow, clock)) => (chat.job_limited_tomorrow)(&clock),
        Some((Ahead::On(day), clock)) => (chat.job_limited_on)(&day, &clock),
        None => String::from(chat.job_limited),
    }
}

fn mark(ran: Option<&JobRan>) -> &'static str {
    ran.and_then(|ran| {
        RunnerKind::ALL
            .into_iter()
            .find(|kind| kind.code() == ran.agent)
    })
    .map_or(RUNNER_ICON, agent_icon)
}

fn agent(ran: &JobRan) -> String {
    match &ran.model {
        Some(model) => format!("{} ({model})", ran.provider),
        None => ran.provider.clone(),
    }
}

/// A span of milliseconds as minutes and seconds, with hours in front once it runs that long.
pub(super) fn clock(span: i64) -> String {
    let seconds = span.max(0) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl ChatView {
    /// How the job `id` goes, as this window heard it, with `ended` as the conversation says.
    pub(super) fn going(&self, id: &str, ended: Option<JobEnd>) -> Going {
        Going::of(self.jobs.get(id), ended)
    }

    /// Counts the time of running jobs again every second while any runs.
    pub(super) fn keep_ticking(&mut self, cx: &mut Context<Self>) {
        let runs = self.lines.iter().any(|line| {
            matches!(line, ToWindow::Job { id, ended, .. }
                if matches!(self.going(id, *ended), Going::Running(_)))
        });
        if !runs {
            self.ticking = None;
            return;
        }
        if self.ticking.is_some() {
            return;
        }
        self.ticking = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if view.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
    }

    pub(super) fn job_card(
        &self,
        theme: &Theme,
        (id, title, brief, ended, ran): (&str, &str, &str, Option<JobEnd>, Option<&JobRan>),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Card {
        let going = self.going(id, ended);
        let ran = self.jobs.get(id).and_then(|now| now.ran.as_ref()).or(ran);
        let stopping = self.jobs_stopping.contains(id);
        let folded = self.jobs_open.find(id, cx);
        let opens = folded.as_ref().is_some_and(|folded| folded.opens());
        let took = going.took(now_ms()).map(|took| format!("({took})"));
        let stop = (going.stoppable() && !stopping).then(|| self.stop_button(theme, id, cx));
        let key = id.to_owned();
        let head = div()
            .id(SharedString::from(format!("job-{id}")))
            .debug_selector({
                let id = id.to_owned();
                move || format!("job-{id}")
            })
            .flex()
            .items_start()
            .gap_2p5()
            .cursor_pointer()
            .child(
                svg()
                    .path(mark(ran))
                    .flex_none()
                    .mt(px(3.))
                    .size(px(16.))
                    .text_color(theme.muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(
                                div()
                                    .debug_selector({
                                        let id = id.to_owned();
                                        move || format!("job-title-{id}")
                                    })
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(prose_in(title, Some(pen))),
                            )
                            .children(ran.map(|ran| {
                                div()
                                    .debug_selector({
                                        let id = id.to_owned();
                                        move || format!("job-pc-{id}")
                                    })
                                    .flex_none()
                                    .max_w(px(PC_WIDTH))
                                    .text_size(px(13.))
                                    .text_color(theme.muted)
                                    .child(line(ran.pc.clone()))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(going.tone(theme))
                            .child(div().min_w_0().child(line(going.said(stopping))))
                            .children(
                                took.map(|took| div().flex_none().child(SharedString::from(took))),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .w(px(ICON_BUTTON_SIDE))
                    .h(px(22.))
                    .children(stop),
            )
            .child(
                svg()
                    .path(if opens { CHEVRON_UP_ICON } else { CHEVRON_ICON })
                    .flex_none()
                    .mt(px(4.))
                    .size(px(14.))
                    .text_color(theme.muted),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                if view.jobs_open.opens(&key) {
                    view.jobs_open.close(&key, cx);
                } else {
                    view.jobs_open.open(key.clone(), (), cx);
                }
                cx.notify();
            }));
        let folded = folded.map(|folded| {
            folded.body(
                div()
                    .pt_3()
                    .child(self.job_details(theme, &going, (brief, ran), pen)),
            )
        });
        card(theme, theme.surface)
            .gap_0()
            .debug_selector({
                let id = id.to_owned();
                move || format!("job-card-{id}")
            })
            .border_t_1()
            .border_color(theme.rim)
            .child(head)
            .children(folded)
    }

    fn stop_button(&self, theme: &Theme, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = id.to_owned();
        icon_button(
            format!("job-stop-{id}"),
            STOP_ICON,
            words().chat.job_stop,
            theme,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            if !matches!(view.link, super::LinkState::Connected) {
                return;
            }
            if view.jobs_stopping.insert(id.clone()) {
                let _ = view.say.send(FromWindow::StopJob { id: id.clone() });
            }
            cx.notify();
        }))
    }

    fn job_details(
        &self,
        theme: &Theme,
        going: &Going,
        (brief, ran): (&str, Option<&JobRan>),
        pen: &Pen,
    ) -> Div {
        let chat = &words().chat;
        let head = |words: String| {
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(SharedString::from(words))
        };
        let row = |when: Option<String>, said: &str, ink: Rgba| {
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(ink)
                        .child(prose_in(said, Some(pen))),
                )
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .line_height(px(18.))
                        .text_color(theme.muted)
                        .children(when.map(SharedString::from)),
                )
        };
        let (now, started) = match going {
            Going::Running(now) | Going::Ended(Some(now), _) => (Some(now), now.started),
            _ => (None, 0),
        };
        let count = now.map_or(0, |now| now.count);
        let mut steps: Vec<Div> =
            vec![row(None, &(chat.job_handed)(&identity::name()), theme.text)];
        if now.is_some() {
            steps.push(row(Some(clock(0)), chat.job_started, theme.text));
        }
        let skipped = now.map_or(0, |now| {
            usize::try_from(now.count)
                .unwrap_or(usize::MAX)
                .saturating_sub(now.steps.len())
        });
        if skipped > 0 {
            steps.push(row(None, "…", theme.muted));
        }
        for step in now.iter().flat_map(|now| now.steps.iter()) {
            steps.push(row(Some(clock(step.at - started)), &step.said, theme.text));
        }
        if let Going::Ended(_, end) = going {
            let when = now.map(|_| clock(end.at - started));
            let ink = if end.finished || end.stopped {
                theme.text
            } else {
                theme.danger
            };
            let said = ended(end, now_ms(), &TimeZone::system());
            steps.push(row(when, &said, ink));
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pt_3()
            .border_t_1()
            .border_color(theme.line)
            .text_size(px(13.))
            .line_height(px(18.))
            .children(ran.map(|ran| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(head(String::from(chat.job_agent)))
                    .child(prose_in(&agent(ran), Some(pen)))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(head(if count > 0 {
                        format!("{} ({})", chat.job_steps, (chat.job_count)(count))
                    } else {
                        String::from(chat.job_steps)
                    }))
                    .children(steps),
            )
            .when(!brief.is_empty(), |details| {
                details.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(head(String::from(chat.job_brief)))
                        .child(prose_in(brief, Some(pen))),
                )
            })
    }
}

#[cfg(test)]
#[path = "job_card.test.rs"]
mod tests;
