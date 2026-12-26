//! Sharing what the windows show with the other PCs: the backlog, lines from another PC, and
//! lines shown before.

use std::collections::HashSet;
use std::collections::VecDeque;

use dotori_link::window::ToWindow;

use super::AppChannel;
use super::BACKLOG;
use super::Backlog;
use super::Followed;
use super::Taken;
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

fn at_of(line: &str) -> Option<i64> {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()?
        .get("at")?
        .as_i64()
        .filter(|at| *at > 0)
}

impl AppChannel {
    /// Shows a line the windows of the PC `pc` were shown as line `seq` of its run `run`, once
    /// the windows here show that run's backlog.
    pub fn show_line(&self, line: &str, pc: &str, run: &str, seq: u64) -> Followed {
        let parsed = serde_json::from_str::<ToWindow>(line).ok();
        let shown = parsed.as_ref().is_some_and(|shown| {
            !matches!(
                shown,
                ToWindow::BrowserAt { .. }
                    | ToWindow::Live { .. }
                    | ToWindow::Working { .. }
                    | ToWindow::Named { .. }
                    | ToWindow::Reveal { .. }
                    | ToWindow::Again
            )
        });
        if !shown {
            return Followed::Passed;
        }
        let mut held = self.hub.held();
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
        if let Some(ToWindow::Job {
            id,
            ended: None,
            at,
            ..
        }) = parsed
            && !id.is_empty()
        {
            self.hub.jobs.send_if_modified(|jobs| {
                if jobs
                    .get(&id)
                    .is_some_and(|known| known.ended.is_some_and(|end| end.at <= at))
                {
                    jobs.remove(&id);
                    true
                } else {
                    false
                }
            });
        }
        self.hub
            .publish_held(&mut held, line.to_owned(), None, None);
        Followed::Shown
    }

    /// Says that the backlog asked for after [`Followed::Behind`] will not come, so the next
    /// line asks again.
    pub fn ask_failed(&self) {
        self.hub.held().behind = false;
    }

    /// The lines every window here shows now, for another PC.
    pub fn backlog(&self) -> Backlog {
        let held = self.hub.held();
        Backlog {
            run: self.run.clone(),
            lines: held.lines.iter().cloned().collect(),
            seq: held.seq,
        }
    }

    /// Says whether this PC answers the owner now. The lines its windows are shown while it
    /// does are its own, and another PC may never have seen them, as when the two PCs could not
    /// reach each other and each answered.
    pub fn answering(&self, answering: bool) {
        self.hub.held().answering = answering;
    }

    /// The lines shown here while this PC answered that no backlog taken since has held, for
    /// the PC that answers now to add to its own.
    pub fn own_lines(&self) -> Vec<String> {
        self.hub.held().apart.iter().cloned().collect()
    }

    /// Adds the lines another PC showed that the windows here lack, each after the lines here
    /// shown at or before it, and shows every window the result. A line that carries no time,
    /// such as a card's outcome, goes with the line before it. Says whether any was added.
    pub fn add_lines(&self, lines: Vec<String>) -> bool {
        let mut held = self.hub.held();
        let added = merged(&held.lines, lines);
        if added == held.lines {
            return false;
        }
        held.lines = added;
        drop(held);
        self.hub.again.send_modify(|again| *again += 1);
        true
    }

    /// Shows every window the backlog of the PC `pc` in place of what it showed, so windows on
    /// every PC show the same conversation even when this PC linked after it began.
    pub fn take_backlog(&self, pc: &str, backlog: Backlog) {
        let mut held = self.hub.held();
        held.apart.retain(|line| !backlog.lines.contains(line));
        let skip = backlog.lines.len().saturating_sub(BACKLOG);
        held.lines = backlog.lines.into_iter().skip(skip).collect();
        held.taken = Some(Taken {
            pc: pc.to_owned(),
            run: backlog.run,
            seq: backlog.seq,
        });
        held.behind = false;
        drop(held);
        self.hub.again.send_modify(|again| *again += 1);
    }

    /// The channels and places of the other channels' lines windows are shown now.
    pub fn shown_places(&self) -> HashSet<(String, String)> {
        places(
            &self
                .hub
                .shown
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .lines,
        )
    }

    /// Puts lines said before dotori started ahead of everything windows are shown, without
    /// sending them to the other PCs.
    pub fn show_earlier(&self, lines: &[ToWindow]) {
        let earlier: Vec<String> = lines
            .iter()
            .filter_map(|line| self.hub.shaped(line.clone()))
            .filter_map(|line| serde_json::to_string(&line).ok())
            .collect();
        let mut shown = self
            .hub
            .shown
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let backlog = &mut shown.lines;
        let room = BACKLOG.saturating_sub(backlog.len());
        for line in earlier.into_iter().rev().take(room) {
            backlog.push_front(line);
        }
    }
}

#[cfg(test)]
#[path = "backlog.test.rs"]
mod tests;
