use super::*;

#[test]
fn a_failure_is_tried_again_after_waits_that_grow() {
    let mut retries = Retries::default();
    let started = Instant::now();
    assert!(!retries.due(true, started), "the first look only plans");

    let mut tried_at = Vec::new();
    let mut now = started;
    while tried_at.len() < 3 {
        now += Duration::from_secs(1);
        if retries.due(true, now) {
            tried_at.push(now - started);
        }
    }
    let second = Duration::from_secs(1);
    assert!(
        tried_at[0] >= FIRST / 2 && tried_at[0] <= FIRST + second,
        "{tried_at:?}"
    );
    let gaps = [tried_at[1] - tried_at[0], tried_at[2] - tried_at[1]];
    assert!(
        gaps[0] >= FIRST && gaps[0] <= FIRST * 2 + second,
        "{gaps:?}"
    );
    assert!(
        gaps[1] >= FIRST * 2 && gaps[1] <= FIRST * 4 + second,
        "{gaps:?}"
    );
}

#[test]
fn once_nothing_fails_the_waits_start_over() {
    let mut retries = Retries::default();
    let mut now = Instant::now();
    retries.due(true, now);
    now += MOST;
    assert!(retries.due(true, now));
    assert!(!retries.due(false, now));

    assert!(!retries.due(true, now), "a new failure is planned again");
    now += FIRST;
    assert!(retries.due(true, now));
}
