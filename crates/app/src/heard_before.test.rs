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

#[tokio::test]
async fn nothing_said_before_the_restored_backup_is_asked_for() {
    let folder = dotori_testing::folder("heard-before");
    let channel = ChannelId::parse("telegram").expect("valid");
    for (lives_since, erased) in [(0, None), (5_000, Some(at_ms(5_000)))] {
        let before = Recorded::new(SqliteStore::new(folder.join("record"), "one"), lives_since);
        assert_eq!(before.earlier(&channel).await.expect("read").erased, erased);
    }
}
