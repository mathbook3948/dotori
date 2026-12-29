//! Whether another PC may have run a routine's time without this PC knowing. A PC that woke up
//! or lost the others takes the main session before it hears them, and a time that came while it
//! heard no one may have been run already.

use std::sync::Arc;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_connectors::peer::lease::Gap;

use crate::main_session::Linked;
use crate::main_session::MAIN_JOB;

use super::LOOK_EVERY;
use super::Routines;

/// Tells the routine channel which times this PC cannot answer for.
pub(crate) trait Elsewhere: Send + Sync {
    /// When this PC took the main session, in Unix milliseconds, if another PC may have run the
    /// time `slot` before that and has not told this PC yet.
    fn may_have_run_before(&self, slot: i64) -> Option<i64>;
}

/// The owner's other PCs, which tell the runs they know of whenever they link or run one.
pub(crate) struct OtherPcs {
    pub(crate) linked: Option<Linked>,
    pub(crate) routines: Arc<Routines>,
}

impl Elsewhere for OtherPcs {
    fn may_have_run_before(&self, slot: i64) -> Option<i64> {
        let linked = self.linked.as_ref()?;
        let gap = linked.keeper.gap(MAIN_JOB)?;
        unheard(&gap, &linked.hub.approved(), slot, |pc, at| {
            self.routines.told_after(pc, at)
        })
        .then(|| {
            let took = gap.to.duration_since(UNIX_EPOCH).unwrap_or_default();
            i64::try_from(took.as_millis()).unwrap_or_default()
        })
    }
}

/// Whether another PC may have run `slot` in `gap`, and neither the PC that ran the main session
/// before it nor all of `others` told their runs since. A PC runs a time when it next looks, so
/// what it said before then leaves that time open.
pub(super) fn unheard(
    gap: &Gap,
    others: &[String],
    slot: i64,
    told_after: impl Fn(&str, i64) -> bool,
) -> bool {
    let at = UNIX_EPOCH + Duration::from_millis(u64::try_from(slot).unwrap_or_default());
    let looked = slot.saturating_add(i64::try_from(LOOK_EVERY.as_millis()).unwrap_or_default());
    let told = |pc: &str| told_after(pc, looked);
    gap.covers(at, LOOK_EVERY)
        && !gap.holder.as_deref().is_some_and(&told)
        && !others.iter().all(|pc| told(pc))
}
