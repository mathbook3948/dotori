//! The card of a job dotori handed to a sub-session: its name and what it does now, folding out
//! to every step it took and what was asked. It only shows the job, and never asks anything.

use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_link::window::JobEnd;
use dotori_link::window::JobNow;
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

use super::ChatView;
use super::entering;
use super::header::name_pill;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHEVRON_ICON;
use crate::window::icons::CHEVRON_UP_ICON;
use crate::window::icons::RUNNER_ICON;
use crate::window::identity;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::now;
use crate::window::parts::on_dotori_side;
use crate::window::parts::prose_in;
use crate::window::select::Pen;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

const TICK: Duration = Duration::from_secs(1);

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
                });
                Self::Ended(Some(now.clone()), end)
            }
            (now, Some(end)) => Self::Ended(now.cloned(), end),
            (Some(now), None) => Self::Running(now.clone()),
            (None, None) => Self::Waiting,
        }
    }

    fn said(&self) -> String {
        let chat = &words().chat;
        match self {
            Self::Waiting => String::from(chat.job_waiting),
            Self::Running(now) => now
                .steps
                .last()
                .map_or_else(|| String::from(chat.job_started), |step| step.said.clone()),
            Self::Ended(_, end) if end.finished => String::from(chat.job_finished),
            Self::Ended(..) => String::from(chat.job_failed),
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
            Self::Ended(_, end) if !end.finished => theme.danger,
            _ => theme.muted,
        }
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

    pub(super) fn head_jobs(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let running: Vec<(usize, String)> = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(n, line)| match line {
                ToWindow::Job { id, ended, .. }
                    if matches!(self.going(id, *ended), Going::Running(_)) =>
                {
                    Some((n, id.clone()))
                }
                _ => None,
            })
            .collect();
        let (n, id) = running.last().cloned()?;
        let count = running.len();
        Some(
            name_pill(theme)
                .id("head-jobs")
                .cursor_pointer()
                .child(
                    svg()
                        .path(RUNNER_ICON)
                        .flex_none()
                        .size(px(12.))
                        .text_color(theme.muted),
                )
                .when(count > 1, |pill| {
                    pill.child(
                        div()
                            .text_color(theme.muted)
                            .child(SharedString::from(count.to_string())),
                    )
                })
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.jobs_open.entry(id.clone()).or_insert_with(|| now(cx));
                    view.go_to_line(n, cx);
                })),
        )
    }

    pub(super) fn job_card(
        &self,
        theme: &Theme,
        (id, title, about, ended): (&str, &str, &str, Option<JobEnd>),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Div {
        let going = self.going(id, ended);
        let opened = self.jobs_open.get(id).copied();
        let said = going.said();
        let said = match going.took(now_ms()) {
            Some(took) => format!("{said} ({took})"),
            None => said,
        };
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
                    .path(RUNNER_ICON)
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
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(prose_in(title, Some(pen))),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(going.tone(theme))
                            .child(prose_in(&said, Some(pen))),
                    ),
            )
            .child(
                svg()
                    .path(if opened.is_some() {
                        CHEVRON_UP_ICON
                    } else {
                        CHEVRON_ICON
                    })
                    .flex_none()
                    .mt(px(4.))
                    .size(px(14.))
                    .text_color(theme.muted),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                if view.jobs_open.remove(&key).is_none() {
                    view.jobs_open.insert(key.clone(), now(cx));
                }
                cx.notify();
            }));
        let folded = opened.map(|at| {
            let elapsed = now(cx).saturating_duration_since(at);
            let progress = if MESSAGE_ENTER.moving(elapsed) {
                MESSAGE_ENTER.at(elapsed)
            } else {
                1.0
            };
            entering(self.job_details(theme, &going, about, pen), progress)
        });
        on_dotori_side(
            div()
                .debug_selector({
                    let id = id.to_owned();
                    move || format!("job-card-{id}")
                })
                .flex()
                .flex_col()
                .gap_3()
                .px_4()
                .py_3()
                .rounded_xl()
                .card(theme)
                .w_full()
                .child(head)
                .children(folded),
        )
    }

    fn job_details(&self, theme: &Theme, going: &Going, about: &str, pen: &Pen) -> Div {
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
            let said = if end.finished {
                chat.job_finished
            } else {
                chat.job_failed
            };
            let ink = if end.finished {
                theme.text
            } else {
                theme.danger
            };
            steps.push(row(when, said, ink));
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
            .when(!about.is_empty(), |details| {
                details.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(head(String::from(chat.job_asked)))
                        .child(prose_in(about, Some(pen))),
                )
            })
    }
}

#[cfg(test)]
#[path = "job_card.test.rs"]
mod tests;
