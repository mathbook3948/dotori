//! Showing a stretch of the conversation from long ago in the conversation's own place, once the
//! owner picked a line of it in the search. The window holds only the latest lines, so the stretch
//! is read from the raw record around the picked line, and more of it as the owner scrolls near
//! either end. The composer stays as it is, and the latest lines come back when the owner asks
//! for them, sends something, or scrolls down past the newest line.
//!
//! The lines of a stretch are numbered from [`FAR`], downward for the ones read later that came
//! before, so what a line's number stands for never changes and never meets a latest line's.

use dotori_core::record::RecordError;
use dotori_link::window::ToWindow;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::Focusable;
use gpui::ListState;
use gpui::MouseButton;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::ChatView;
use super::Follow;
use super::HEAD;
use super::Showing;
use super::TURN_SPACE;
use crate::home::Home;
use crate::past;
use crate::past::Past;
use crate::past::Run;
use crate::past::Said;
use crate::query::Query;
use crate::when::Mark;
use crate::when::marks;
use crate::when::said_at;
use crate::window::feed::Feed;
use crate::window::find::Closed;
use crate::window::find::FindView;
use crate::window::find::Picked;
use crate::window::focus::TabStopExt;
use crate::window::icons::SEARCH_ICON;
use crate::window::parts::inked_icon_button;
use crate::window::theme::Theme;
use crate::window::wheel::Wheel;
use crate::words::words;

const FAR: usize = usize::MAX / 2;
const AROUND: usize = 40;
const NEAR_START: usize = 10;
const NEAR_END: usize = 30;
const SAME_WITHIN_MS: u64 = 60_000;

/// A stretch of the conversation read back from the record.
pub(super) struct Earlier {
    pub(super) first: usize,
    pub(super) lines: Vec<ToWindow>,
    pub(super) scroll: Feed,
    pub(super) wheel: Wheel<ListState>,
    marks: Vec<Mark>,
    marked: Option<(usize, Date)>,
    older: Option<String>,
    newer: Option<String>,
    reading: Option<Task<()>>,
    failed_at: Option<usize>,
}

impl Earlier {
    fn new(run: Run, picked: &Said) -> Option<Self> {
        let at = run
            .lines
            .iter()
            .position(|said| (&said.id, said.nth) == (&picked.id, picked.nth))?;
        let scroll = Feed::new();
        scroll.hold(run.lines.len(), false);
        scroll.show_line(at, px(HEAD + TURN_SPACE));
        Some(Self {
            first: FAR,
            lines: shown(run.lines),
            wheel: Wheel::over(scroll.list()),
            scroll,
            marks: Vec::new(),
            marked: None,
            older: run.older,
            newer: run.newer,
            reading: None,
            failed_at: None,
        })
    }

    pub(super) fn mark(&mut self, zone: &TimeZone, today: Date) {
        if self.marked != Some((self.lines.len(), today)) {
            self.marks = marks(&self.lines, zone, today);
            self.marked = Some((self.lines.len(), today));
        }
        self.scroll.hold(self.lines.len(), false);
    }

    pub(super) fn ended(&self) -> bool {
        self.newer.is_none() && self.scroll.at_end()
    }

    fn line(&self, n: usize) -> Option<&ToWindow> {
        self.lines.get(n.checked_sub(self.first)?)
    }

    fn wanted(&self) -> Option<Side> {
        if self.reading.is_some() || !self.scroll.laid_out() {
            return None;
        }
        let top = self.scroll.top();
        if self.failed_at == Some(top) {
            return None;
        }
        if let Some(older) = self.older.clone().filter(|_| top < NEAR_START) {
            return Some(Side::Older(older));
        }
        self.newer
            .clone()
            .filter(|_| top + NEAR_END >= self.scroll.items())
            .map(Side::Newer)
    }

    fn take(&mut self, side: &Side, read: Result<Run, RecordError>) {
        let run = match read {
            Ok(run) => run,
            Err(error) => {
                eprintln!("dotori: the record cannot be read further: {error}");
                self.failed_at = Some(self.scroll.top());
                return;
            }
        };
        self.failed_at = None;
        match side {
            Side::Older(_) => {
                self.older = run.older;
                self.first -= run.lines.len();
                self.scroll.put_before(run.lines.len());
                self.lines.splice(0..0, shown(run.lines));
            }
            Side::Newer(_) => {
                self.newer = run.newer;
                self.lines.extend(shown(run.lines));
            }
        }
    }
}

#[derive(Clone, Debug)]
enum Side {
    Older(String),
    Newer(String),
}

fn shown(said: Vec<Said>) -> Vec<ToWindow> {
    said.into_iter().map(|said| said.line).collect()
}

impl ChatView {
    pub(super) fn find_topic_names(&self) -> std::collections::HashMap<String, String> {
        let mut names: std::collections::HashMap<String, String> = self
            .home
            .as_ref()
            .and_then(|home| crate::topics::Topics::of(home).all().ok())
            .unwrap_or_default()
            .into_iter()
            .map(|topic| (topic.id, topic.name))
            .collect();
        for topic in &self.topics {
            names.insert(topic.id.clone(), topic.name.clone());
        }
        names
    }

    /// Opens the search over the conversation, as it was left.
    pub(crate) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.showing != Showing::Chat {
            return;
        }
        self.topic_remove = None;
        let topic_names = self.find_topic_names();
        match &self.find {
            Some(find) => find.update(cx, |find, cx| {
                find.set_topics(topic_names);
                find.reopen(cx);
            }),
            None => {
                let Some(record) = self.home.as_ref().map(Home::record) else {
                    return;
                };
                let find = cx.new(|cx| {
                    let mut view = FindView::new(record, cx);
                    view.set_topics(topic_names);
                    view
                });
                cx.subscribe(&find, |chat, _, _: &Closed, cx| chat.back_to_chat(cx))
                    .detach();
                cx.subscribe(&find, |chat, _, picked: &Picked, cx| {
                    chat.go_to_found(picked.0.clone(), picked.1.clone(), cx);
                })
                .detach();
                self.find = Some(find);
            }
        }
        if let Some(find) = &self.find {
            window.focus(&find.focus_handle(cx), cx);
        }
        self.turn_to(Showing::Find, cx);
    }

    /// The button that opens the search, where there is a record to look through.
    pub(super) fn find_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        div().when(self.home.is_some(), |strip| {
            strip.child(
                inked_icon_button("find", SEARCH_ICON, words().chat.find, theme.text, theme)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .in_tab_order(theme)
                    .on_click(
                        cx.listener(|view, _: &ClickEvent, window, cx| view.open_find(window, cx)),
                    ),
            )
        })
    }

    pub(super) fn find_card(&self) -> Option<Div> {
        let find = self
            .find
            .clone()
            .filter(|_| self.showing == Showing::Find)?;
        Some(div().absolute().inset_0().child(find))
    }

    fn go_to_found(&mut self, picked: Said, query: Query, cx: &mut Context<Self>) {
        self.finding = None;
        let can_switch = picked.topic != self.topic
            && matches!(self.link, super::LinkState::Connected)
            && picked
                .topic
                .as_deref()
                .is_none_or(|target| self.topics.iter().any(|topic| topic.id == target));
        if can_switch {
            let target = picked.topic.clone();
            self.topic = target.clone();
            self.replying = None;
            self.watched_sent = None;
            self.pending_reveal = None;
            self.pending_found = Some((target.clone(), picked, query));
            let _ = self
                .say
                .send(dotori_link::window::FromWindow::OpenTopic { topic: target });
            self.back_to_chat(cx);
            return;
        }
        self.pending_found = None;
        self.open_found_in_current_topic(picked, query, cx);
    }

    pub(super) fn open_found_in_current_topic(
        &mut self,
        picked: Said,
        query: Query,
        cx: &mut Context<Self>,
    ) {
        self.finding = None;
        if picked.topic == self.topic
            && let Some(n) = self.latest_like(&picked.line)
        {
            self.leave_earlier(cx);
            self.scroll.hold(self.lines.len(), self.card.kind.is_some());
            self.selection.seek(query);
            self.go_to_line(n, cx);
            if self.showing == Showing::Find {
                self.back_to_chat(cx);
            }
            return;
        }
        let Some(record) = self.home.as_ref().map(Home::record) else {
            return;
        };
        let id = picked.id.clone();
        let expected_showing = self.showing;
        let read = cx.background_spawn(async move { Past::open(&record)?.around(&id, AROUND) });
        self.finding = Some(cx.spawn(async move |view, cx| {
            let read: Result<Run, RecordError> = read.await;
            let _ = view.update(cx, |view, cx| {
                let earlier = match read {
                    Ok(run) => Earlier::new(run, &picked),
                    Err(error) => {
                        eprintln!("dotori: the record cannot be read: {error}");
                        None
                    }
                };
                if view.showing != expected_showing {
                    return;
                }
                match earlier {
                    Some(earlier) => {
                        view.switch_lines(cx);
                        view.look_at_files(&earlier.lines, cx);
                        view.earlier = Some(earlier);
                        view.selection.seek(query);
                        if view.showing == Showing::Find {
                            view.back_to_chat(cx);
                        }
                    }
                    None => {
                        if view.showing == Showing::Find
                            && let Some(find) = &view.find
                        {
                            find.update(cx, |find, cx| find.fail(cx));
                        }
                    }
                }
            });
        }));
    }

    fn latest_like(&self, said: &ToWindow) -> Option<usize> {
        let (text, at) = (past::text_of(said)?, said_at(said)?);
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                std::mem::discriminant(*line) == std::mem::discriminant(said)
                    && past::text_of(line) == Some(text)
            })
            .filter_map(|(n, line)| Some((said_at(line)?.abs_diff(at), n)))
            .filter(|(apart, _)| *apart <= SAME_WITHIN_MS)
            .min()
            .map(|(_, n)| n)
    }

    /// Puts the latest lines back in place of an earlier stretch, scrolled to the newest.
    pub(super) fn leave_earlier(&mut self, cx: &mut Context<Self>) {
        if self.earlier.take().is_some() {
            self.switch_lines(cx);
        }
    }

    fn switch_lines(&mut self, cx: &mut Context<Self>) {
        self.selection.forget();
        self.long_open.clear();
        self.menu = None;
        self.jump = None;
        self.hovered = None;
        self.wheel.stop();
        self.follow = Follow::Kept;
        cx.notify();
    }

    pub(super) fn read_on(&mut self, cx: &mut Context<Self>) {
        let Some(side) = self.earlier.as_ref().and_then(Earlier::wanted) else {
            return;
        };
        let Some(record) = self.home.as_ref().map(Home::record) else {
            return;
        };
        let asked = side.clone();
        let read = cx.background_spawn(async move {
            let mut past = Past::open(&record)?;
            match asked {
                Side::Older(id) => past.before(&id, AROUND),
                Side::Newer(id) => past.after(&id, AROUND),
            }
        });
        let reading = cx.spawn(async move |view, cx| {
            let read: Result<Run, RecordError> = read.await;
            let _ = view.update(cx, |view, cx| {
                if let Ok(run) = &read {
                    let lines: Vec<ToWindow> = shown(run.lines.clone());
                    view.look_at_files(&lines, cx);
                }
                if let Some(earlier) = &mut view.earlier {
                    earlier.reading = None;
                    earlier.take(&side, read);
                }
                cx.notify();
            });
        });
        if let Some(earlier) = &mut self.earlier {
            earlier.reading = Some(reading);
        }
    }

    /// The column in sight: that of an earlier stretch, or of the latest lines.
    pub(super) fn feed(&self) -> &Feed {
        self.earlier
            .as_ref()
            .map_or(&self.scroll, |earlier| &earlier.scroll)
    }

    pub(super) fn turning(&self) -> &Wheel<ListState> {
        self.earlier
            .as_ref()
            .map_or(&self.wheel, |earlier| &earlier.wheel)
    }

    /// The number of the first line of the column in sight.
    pub(super) fn first_line(&self) -> usize {
        self.earlier.as_ref().map_or(0, |earlier| earlier.first)
    }

    pub(super) fn is_earlier(n: usize) -> bool {
        n >= FAR / 2
    }

    pub(super) fn line_at(&self, n: usize) -> Option<&ToWindow> {
        if Self::is_earlier(n) {
            self.earlier.as_ref()?.line(n)
        } else {
            self.lines.get(n)
        }
    }

    pub(super) fn mark_at(&self, n: usize) -> Option<&Mark> {
        match &self.earlier {
            Some(earlier) if Self::is_earlier(n) => {
                earlier.marks.get(n.checked_sub(earlier.first)?)
            }
            _ => self.marks.get(n),
        }
    }

    /// The lines over line `n`, oldest first.
    pub(super) fn lines_over(&self, n: usize) -> &[ToWindow] {
        match &self.earlier {
            Some(earlier) if Self::is_earlier(n) => {
                &earlier.lines[..n.saturating_sub(earlier.first).min(earlier.lines.len())]
            }
            _ => &self.lines[..n.min(self.lines.len())],
        }
    }
}

#[cfg(test)]
#[path = "earlier.test.rs"]
mod tests;
