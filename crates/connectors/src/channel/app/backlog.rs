//! Sharing what the windows show with the other PCs: the backlog, lines from another PC, and
//! lines shown before.

use std::collections::HashSet;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;

use dotori_link::window::ToWindow;

use super::AppChannel;
use super::BACKLOG;
use super::Backlog;
use super::Followed;
use super::OwnLine;
use super::Taken;
use super::in_main;
use super::places;

fn merged(ours: &VecDeque<String>, theirs: Vec<String>) -> VecDeque<String> {
    let known: HashSet<&str> = ours.iter().map(String::as_str).collect();
    let mut when = i64::MIN;
    let mut missing = Vec::new();
    for line in theirs {
        when = at_of(&line).unwrap_or(when);
        if !known.contains(line.as_str()) {
            missing.push((when, line));
        }
    }
    let mut missing = missing.into_iter().peekable();
    let mut lines = VecDeque::with_capacity(ours.len() + missing.len());
    for line in ours {
        if let Some(at) = at_of(line) {
            while let Some((_, earlier)) = missing.next_if(|(when, _)| *when < at) {
                lines.push_back(earlier);
            }
        }
        lines.push_back(line.clone());
    }
    lines.extend(missing.map(|(_, line)| line));
    let skip = lines.len().saturating_sub(BACKLOG);
    lines.drain(..skip);
    lines
}

pub(super) fn at_of(line: &str) -> Option<i64> {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()?
        .get("at")?
        .as_i64()
        .filter(|at| *at > 0)
}

impl AppChannel {
    /// Shows a line the windows of the PC `pc` were shown in `topic` as line `seq` of its run
    /// `run`, once the windows here show that run's backlog.
    pub fn show_line(
        &self,
        topic: Option<&str>,
        line: &str,
        pc: &str,
        run: &str,
        seq: u64,
    ) -> Followed {
        let Ok(parsed) = serde_json::from_str::<ToWindow>(line) else {
            return Followed::Passed;
        };
        if matches!(
            parsed,
            ToWindow::BrowserAt { .. }
                | ToWindow::Live { .. }
                | ToWindow::Working { .. }
                | ToWindow::Named { .. }
                | ToWindow::Reveal { .. }
                | ToWindow::Again
                | ToWindow::JobStopFailed { .. }
                | ToWindow::Topics { .. }
                | ToWindow::Topic { .. }
                | ToWindow::From { .. }
        ) {
            return Followed::Passed;
        }
        let topic_key = topic.map(str::to_owned);
        {
            let mut map = self.hub.shown_map();
            let held = map.entry(topic_key.clone()).or_default();
            let behind = held.behind;
            match held.taken.as_mut() {
                Some(taken) if taken.pc == pc && taken.run == run => {
                    if seq <= taken.seq {
                        return Followed::Passed;
                    }
                    taken.seq = seq;
                }
                _ if behind => return Followed::Passed,
                _ => {
                    held.behind = true;
                    return Followed::Behind;
                }
            }
            if let ToWindow::Job {
                id,
                ended: None,
                at,
                ..
            } = &parsed
                && !id.is_empty()
            {
                self.hub.jobs.send_if_modified(|jobs| {
                    if jobs
                        .get(id)
                        .is_some_and(|known| known.ended.is_some_and(|end| end.at <= *at))
                    {
                        jobs.remove(id);
                        true
                    } else {
                        false
                    }
                });
            }
            self.hub
                .publish_held(topic_key.clone(), held, line.to_owned(), None, None);
        }
        self.hub.note_event(&topic_key, &parsed, true);
        Followed::Shown
    }

    /// Says that the backlog asked for after [`Followed::Behind`] will not come, so the next
    /// line asks again.
    pub fn ask_failed(&self, topic: Option<&str>) {
        if let Some(held) = self.hub.shown_map().get_mut(&topic.map(str::to_owned)) {
            held.behind = false;
        }
    }

    /// The lines every window here shows now for `topic`, for another PC.
    pub fn backlog(&self, topic: Option<&str>) -> Backlog {
        let topic_key = topic.map(str::to_owned);
        let map = self.hub.shown_map();
        let (lines, seq) = map.get(&topic_key).map_or_else(
            || (Vec::new(), 0),
            |held| (held.lines.iter().cloned().collect(), held.seq),
        );
        Backlog {
            run: self.run.clone(),
            lines,
            seq,
            topic: topic_key,
        }
    }

    /// Says whether this PC answers the owner now. The lines its windows are shown while it
    /// does are its own, and another PC may never have seen them, as when the two PCs could not
    /// reach each other and each answered.
    pub fn answering(&self, answering: bool) {
        self.hub.answering.store(answering, Ordering::Relaxed);
    }

    /// The lines shown here in `topic` while this PC answered, and the owner's words said here,
    /// that the PC that answers has not shown since, for that PC to add to its own.
    pub fn own_lines(&self, topic: Option<&str>) -> Vec<OwnLine> {
        self.hub
            .shown_map()
            .get(&topic.map(str::to_owned))
            .map(|held| held.apart.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// The ids of the owner's messages the windows here show.
    pub fn said_here(&self) -> Vec<String> {
        self.hub.named().shown.iter().cloned().collect()
    }

    /// Notes that the PC that answers shows the owner's messages `ids`.
    pub fn answerer_shows(&self, ids: &[String]) {
        for held in self.hub.shown_map().values_mut() {
            held.apart
                .retain(|own| own.said.as_ref().is_none_or(|said| !ids.contains(said)));
        }
    }

    /// Puts the lines the windows here showed and lost to another PC's backlog back, once this
    /// PC answers and no other PC is left to add them.
    pub fn show_own_lines(&self) {
        for topic in self.own_topics() {
            let lines = {
                let map = self.hub.shown_map();
                map.get(&topic).map_or_else(Vec::new, |held| {
                    held.apart.iter().map(|own| own.line.clone()).collect()
                })
            };
            self.add(topic, lines);
        }
    }

    /// Every topic that currently holds lines [`Self::own_lines`] gives.
    pub fn own_topics(&self) -> Vec<Option<String>> {
        self.hub
            .shown_map()
            .iter()
            .filter(|(_, held)| !held.apart.is_empty())
            .map(|(topic, _)| topic.clone())
            .collect()
    }

    /// Adds the lines another PC showed in `topic` that the windows here lack, each after the
    /// lines here shown at or before it, and shows every window the result. A line that carries
    /// no time, such as a card's outcome, goes with the line before it. Says whether any was
    /// added.
    pub fn add_lines(&self, topic: Option<&str>, lines: Vec<OwnLine>) -> bool {
        let lines = {
            let mut named = self.hub.named();
            lines
                .into_iter()
                .filter(|own| own.said.clone().is_none_or(|said| named.show(said)))
                .map(|own| own.line)
                .collect()
        };
        self.add(topic.map(str::to_owned), lines)
    }

    fn add(&self, topic_key: Option<String>, lines: Vec<String>) -> bool {
        let mut map = self.hub.shown_map();
        let held = map.entry(topic_key.clone()).or_default();
        let added = merged(&held.lines, lines);
        if added == held.lines {
            return false;
        }
        let in_main = in_main::differ(&held.lines, &added);
        held.lines = added;
        drop(map);
        self.hub.show_again(topic_key, in_main);
        true
    }

    /// Shows every window viewing `backlog.topic` the backlog of the PC `pc` in place of what it
    /// showed, so windows on every PC show the same conversation even when this PC linked after
    /// it began.
    pub fn take_backlog(&self, pc: &str, backlog: Backlog) {
        let topic_key = backlog.topic.clone();
        let parsed_lines: Vec<ToWindow> = backlog
            .lines
            .iter()
            .filter_map(|line| serde_json::from_str::<ToWindow>(line).ok())
            .collect();
        let in_main = {
            let mut map = self.hub.shown_map();
            let held = map.entry(topic_key.clone()).or_default();
            held.apart.retain(|own| !backlog.lines.contains(&own.line));
            let skip = backlog.lines.len().saturating_sub(BACKLOG);
            let lines = backlog.lines.into_iter().skip(skip).collect();
            let in_main = in_main::differ(&held.lines, &lines);
            held.lines = lines;
            held.taken = Some(Taken {
                pc: pc.to_owned(),
                run: backlog.run,
                seq: backlog.seq,
            });
            held.behind = false;
            in_main
        };
        for event in &parsed_lines {
            self.hub.note_event(&topic_key, event, false);
        }
        self.hub.show_again(topic_key, in_main);
    }

    /// The channels and places of the other channels' lines windows are shown now.
    pub fn shown_places(&self) -> HashSet<(String, String)> {
        let map = self.hub.shown_map();
        let mut out = HashSet::new();
        for shown in map.values() {
            out.extend(places(&shown.lines));
        }
        out
    }

    /// Puts lines said in `topic` before dotori started ahead of everything windows are shown,
    /// without sending them to the other PCs.
    pub fn show_earlier(&self, topic: Option<&str>, lines: &[ToWindow]) {
        let topic_key = topic.map(str::to_owned);
        let shaped: Vec<ToWindow> = lines
            .iter()
            .filter_map(|line| self.hub.shaped(line.clone()))
            .collect();
        let earlier: Vec<String> = shaped
            .iter()
            .filter_map(|line| serde_json::to_string(line).ok())
            .collect();
        {
            let mut map = self.hub.shown_map();
            let backlog = &mut map.entry(topic_key.clone()).or_default().lines;
            let room = BACKLOG.saturating_sub(backlog.len());
            for line in earlier.into_iter().rev().take(room) {
                backlog.push_front(line);
            }
        }
        for event in &shaped {
            self.hub.note_event(&topic_key, event, false);
        }
    }
}

#[cfg(test)]
#[path = "backlog.test.rs"]
mod tests;
