//! One stretch of browsing on one site, from the footprints the browser left, and what it says
//! about whether the site is worth a skill. A stretch ends when the browser has been quiet on that
//! site for a while. It is worth a look only when it was long, when something failed and later
//! worked, when the owner took the browser over, or when the site's own skill was shown and a call
//! still failed.

use dotori_mcp::browser::READ;
use dotori_mcp::browser::RUN;
use dotori_mcp::trail::RETURN;
use dotori_mcp::trail::TAKEOVER;

use crate::pc_store::Stored;

/// How long the browser must be quiet on a site for its stretch to be over, in milliseconds.
pub(crate) const QUIET_MS: i64 = 3 * 60 * 1000;
/// The longest the owner's hold on the browser keeps a stretch open without a footprint, in
/// milliseconds.
pub(crate) const HELD_MOST_MS: i64 = 60 * 60 * 1000;
/// A stretch with more calls than this is long.
pub(crate) const MOST_CALLS: usize = 6;

/// Why a stretch is worth reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Signal {
    Long,
    Recovered,
    Takeover,
    MissedWithSkill,
}

impl Signal {
    /// What the model is told about the stretch.
    pub(crate) fn said(self) -> &'static str {
        match self {
            Self::Long => "the browser was called many times on this site",
            Self::Recovered => {
                "a call failed and a later call worked, so the way that worked is worth keeping"
            }
            Self::Takeover => {
                "the owner took the browser over, so there was a step the assistant could not do alone"
            }
            Self::MissedWithSkill => {
                "a call failed after dotori named this site's skill, so a step of the skill may be wrong or missing"
            }
        }
    }
}

/// The footprints of one site that were not read yet, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Episode {
    steps: Vec<Stored>,
}

impl Episode {
    pub(crate) fn new(steps: Vec<Stored>) -> Self {
        Self { steps }
    }

    pub(crate) fn steps(&self) -> &[Stored] {
        &self.steps
    }

    /// The number of the newest footprint, which reading the stretch marks as read.
    pub(crate) fn last_seq(&self) -> Option<i64> {
        self.steps.last().map(|step| step.seq)
    }

    fn held(&self) -> bool {
        self.steps
            .iter()
            .rev()
            .find(|step| [TAKEOVER, RETURN].contains(&step.footprint.tool.as_str()))
            .is_some_and(|step| step.footprint.tool == TAKEOVER)
    }

    /// Whether the browser has been quiet on the site long enough at `now_ms`. While the owner
    /// holds the browser it counts as busy, up to a limit.
    pub(crate) fn ended(&self, now_ms: i64) -> bool {
        let Some(newest) = self.steps.last().map(|step| step.footprint.at_ms) else {
            return false;
        };
        let quiet = now_ms.saturating_sub(newest);
        quiet > QUIET_MS && (!self.held() || quiet > HELD_MOST_MS)
    }

    fn calls(&self) -> impl Iterator<Item = &Stored> {
        self.steps
            .iter()
            .filter(|step| [RUN, READ].contains(&step.footprint.tool.as_str()))
    }

    /// Why the stretch is worth reading, if it is.
    pub(crate) fn signals(&self) -> Vec<Signal> {
        let mut found = Vec::new();
        if self.calls().count() > MOST_CALLS {
            found.push(Signal::Long);
        }
        let mut failed = false;
        let mut recovered = false;
        for call in self.calls() {
            if call.footprint.ok {
                recovered |= failed;
            } else {
                failed = true;
            }
        }
        if recovered {
            found.push(Signal::Recovered);
        }
        if self
            .steps
            .iter()
            .any(|step| step.footprint.tool == TAKEOVER)
        {
            found.push(Signal::Takeover);
        }
        if self
            .calls()
            .any(|call| call.footprint.skilled && !call.footprint.ok)
        {
            found.push(Signal::MissedWithSkill);
        }
        found
    }
}

#[cfg(test)]
#[path = "episode.test.rs"]
mod tests;
