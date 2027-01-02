use std::time::Duration;
use std::time::UNIX_EPOCH;

use super::*;

#[test]
fn another_pc_may_have_heard_what_came_before_this_one_took_over_or_while_it_is_away() {
    let at = |seconds| UNIX_EPOCH + Duration::from_secs(seconds);
    let gap = Gap {
        holder: None,
        from: Some(at(10)),
        to: at(20),
    };
    let span = |from, to| Some(Apart { from, to });

    for (gap, others, away, expected) in [
        (None, false, false, None),
        (Some(gap.clone()), false, false, None),
        (None, true, false, None),
        (None, true, true, span(None, None)),
        (
            Some(gap.clone()),
            true,
            false,
            span(Some(at(10)), Some(at(20))),
        ),
        (Some(gap), true, true, span(Some(at(10)), None)),
    ] {
        assert_eq!(apart(gap, others, away), expected);
    }
}
