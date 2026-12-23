//! Whether another PC may have run a routine's time without this PC knowing. A PC that woke up
//! or lost the others takes the main session before it hears them, and a time that came while it
//! heard no one may have been run already.

use std::sync::Arc;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_connectors::peer::lease::Gap;

use crate::main_session::Linked;
use crate::main_session::MAIN_JOB;

use super::Routines;

/// Tells the routine channel which times this PC cannot answer for.
pub(crate) trait Elsewhere: Send + Sync {
    /// Whether another PC may have run the time `slot` and has not told this PC yet.
    fn may_have_run(&self, slot: i64) -> bool;
}

/// The owner's other PCs, which tell the runs they know of whenever they link or run one.
pub(crate) struct OtherPcs {
    pub(crate) linked: Option<Linked>,
    pub(crate) routines: Arc<Routines>,
}

impl Elsewhere for OtherPcs {
    fn may_have_run(&self, slot: i64) -> bool {
        self.linked.as_ref().is_some_and(|linked| {
            linked.keeper.gap(MAIN_JOB).is_some_and(|gap| {
                unheard(&gap, &linked.hub.approved(), slot, |pc| {
                    self.routines.told_after(pc, slot)
                })
            })
        })
    }
}

/// Whether `slot` came in `gap` and neither the PC that ran the main session before it nor all
/// of `others` told their runs since.
pub(super) fn unheard(
    gap: &Gap,
    others: &[String],
    slot: i64,
    told: impl Fn(&str) -> bool,
) -> bool {
    let at = UNIX_EPOCH + Duration::from_millis(u64::try_from(slot).unwrap_or_default());
    gap.covers(at) && !gap.holder.as_deref().is_some_and(&told) && !others.iter().all(|pc| told(pc))
}
