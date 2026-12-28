//! The card of a job dotori handed to a sub-session: its name and what it does now, folding out
//! to every step it took and the brief it was handed. It shows how the job goes, lets the owner
//! stop a running job, and never asks anything.

use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_link::window::FromWindow;
use dotori_link::window::JobEnd;
use dotori_link::window::JobNow;
use dotori_link::window::ToWindow;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::Rgba;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use super::ChatView;
use crate::identity;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHEVRON_ICON;
use crate::window::icons::CHEVRON_UP_ICON;
use crate::window::icons::RUNNER_ICON;
use crate::window::parts::Card;
use crate::window::parts::card;
use crate::window::parts::prose_in;
use crate::window::select::Pen;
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
                    stopped: false,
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
            Self::Ended(_, end) if end.finished => String::from(chat.job_finished),
            Self::Ended(_, end) if end.stopped => String::from(chat.job_stopped),
            Self::Ended(..) => String::from(chat.job_failed),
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
        (id, title, brief, ended): (&str, &str, &str, Option<JobEnd>),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Card {
        let going = self.going(id, ended);
        let stopping = self.jobs_stopping.contains(id);
        let folded = self.jobs_open.find(id, cx);
        let opens = folded.as_ref().is_some_and(|folded| folded.opens());
        let said = going.said(stopping);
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
        let stop = (going.stoppable() && !stopping).then(|| {
            let stop_id = id.to_owned();
            div().pt_3().flex().child(
                div()
                    .id(SharedString::from(format!("job-stop-{id}")))
                    .debug_selector({
                        let id = id.to_owned();
                        move || format!("job-stop-{id}")
                    })
                    .flex_none()
                    .px_4()
                    .py_1p5()
                    .rounded_md()
                    .bg(theme.bubble)
                    .text_color(theme.text)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(|button| button.bg(theme.selection))
                    .child(words().chat.job_stop)
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        if !matches!(view.link, super::LinkState::Connected) {
                            return;
                        }
                        if view.jobs_stopping.insert(stop_id.clone()) {
                            let _ = view.say.send(FromWindow::StopJob {
                                id: stop_id.clone(),
                            });
                        }
                        cx.notify();
                    })),
            )
        });
        let folded = folded.map(|folded| {
            folded.body(
                div()
                    .pt_3()
                    .child(self.job_details(theme, &going, brief, pen)),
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
            .children(stop)
            .children(folded)
    }

    fn job_details(&self, theme: &Theme, going: &Going, brief: &str, pen: &Pen) -> Div {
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
            let (said, ink) = if end.finished {
                (chat.job_finished, theme.text)
            } else if end.stopped {
                (chat.job_stopped, theme.text)
            } else {
                (chat.job_failed, theme.danger)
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
