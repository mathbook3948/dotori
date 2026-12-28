use super::*;

#[test]
fn a_span_reads_as_minutes_and_seconds_with_hours_once_it_runs_that_long() {
    assert_eq!(clock(-5), "0:00");
    assert_eq!(clock(9_400), "0:09");
    assert_eq!(clock(754_000), "12:34");
    assert_eq!(clock(3_725_000), "1:02:05");
}

#[test]
fn a_job_reads_as_waiting_running_or_ended_by_what_was_heard() {
    let now = JobNow {
        id: String::from("j"),
        started: 1_000,
        ..JobNow::default()
    };
    assert_eq!(Going::of(None, None), Going::Waiting);
    assert_eq!(Going::of(Some(&now), None), Going::Running(now.clone()));
    let end = JobEnd {
        at: 61_000,
        finished: true,
        stopped: false,
    };
    assert_eq!(Going::of(None, Some(end)), Going::Ended(None, end));
    let told = JobNow {
        ended: Some(end),
        ..now.clone()
    };
    let going = Going::of(Some(&told), None);
    assert_eq!(going, Going::Ended(Some(told.clone()), end));
    assert_eq!(going.took(999_999).as_deref(), Some("1:00"));
    assert_eq!(Going::Running(now).took(10_000).as_deref(), Some("0:09"));
    let resumed = JobNow {
        id: String::from("j"),
        started: 62_000,
        ..JobNow::default()
    };
    assert_eq!(
        Going::of(Some(&resumed), Some(end)),
        Going::Running(resumed)
    );
}
