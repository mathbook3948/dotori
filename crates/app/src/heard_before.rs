//! What the chat channels were heard to say before, from the record every PC of the owner shares,
//! and the time in which another PC may have heard more without this PC knowing.

use std::fmt;
use std::sync::OnceLock;
use std::time::SystemTime;

use dotori_connectors::channel::earlier::Apart;
use dotori_connectors::channel::earlier::Earlier;
use dotori_connectors::channel::earlier::HeardBefore;
use dotori_connectors::channel::earlier::at_ms;
use dotori_connectors::peer::lease::Gap;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::BoxFuture;
use dotori_core::id::ChannelId;

use crate::main_session::Linked;
use crate::main_session::MAIN_JOB;

pub(crate) struct Recorded {
    records: SqliteStore,
    lives_since: i64,
    linked: OnceLock<Linked>,
}

impl fmt::Debug for Recorded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorded").finish_non_exhaustive()
    }
}

impl Recorded {
    /// `lives_since` is when the backup the record comes from was restored, or 0. What was said
    /// before then is not asked for, as it was said to a dotori the restore undid.
    pub(crate) fn new(records: SqliteStore, lives_since: i64) -> Self {
        Self {
            records,
            lives_since,
            linked: OnceLock::new(),
        }
    }

    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    fn apart(&self) -> Option<Apart> {
        let linked = self.linked.get()?;
        let others = linked.hub.approved();
        let here = linked.hub.linked();
        let away = others
            .iter()
            .any(|pc| !here.iter().any(|(key, _)| key == pc));
        apart(linked.keeper.gap(MAIN_JOB), !others.is_empty(), away)
    }
}

fn apart(gap: Option<Gap>, others: bool, away: bool) -> Option<Apart> {
    if !others || (gap.is_none() && !away) {
        return None;
    }
    Some(Apart {
        from: gap.as_ref().and_then(|gap| gap.from),
        to: gap.map(|gap| gap.to).filter(|_| !away),
    })
}

impl HeardBefore for Recorded {
    fn earlier<'a>(&'a self, channel: &'a ChannelId) -> BoxFuture<'a, Result<Earlier, String>> {
        Box::pin(async move {
            let apart = self.apart();
            let earlier = self
                .records
                .earlier(channel.as_str(), SystemTime::now())
                .await
                .map_err(|error| error.to_string())?;
            let erased = earlier
                .erased
                .max((self.lives_since > 0).then(|| at_ms(self.lives_since)));
            Ok(Earlier {
                apart,
                erased,
                ..earlier
            })
        })
    }
}

#[cfg(test)]
#[path = "heard_before.test.rs"]
mod tests;
