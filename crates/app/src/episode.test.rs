use dotori_mcp::trail::Footprint;

use super::*;

const SITE: &str = "https://shop.example";
const T0: i64 = 1_000_000;

fn step(seq: i64, at_ms: i64, tool: &str, ok: bool, skilled: bool) -> Stored {
    Stored {
        seq,
        footprint: Footprint {
            origin: String::from(SITE),
            at_ms,
            tool: tool.to_owned(),
            input: None,
            ok,
            result: None,
            skilled,
        },
    }
}

fn calls(count: usize, ok: bool) -> Vec<Stored> {
    (0..count)
        .map(|n| step(n as i64 + 1, T0 + n as i64 * 1000, RUN, ok, false))
        .collect()
}

#[test]
fn a_stretch_ends_only_after_the_quiet_time() {
    let episode = Episode::new(calls(2, true));
    let newest = T0 + 1000;
    assert!(!episode.ended(newest + QUIET_MS));
    assert!(episode.ended(newest + QUIET_MS + 1));
    assert!(!Episode::new(Vec::new()).ended(newest + QUIET_MS * 10));
}

#[test]
fn a_stretch_stays_open_while_the_owner_holds_the_browser_up_to_a_limit() {
    let mut steps = calls(2, true);
    steps.push(step(3, T0 + 2000, TAKEOVER, true, false));
    let held = Episode::new(steps.clone());
    assert!(!held.ended(T0 + 2000 + QUIET_MS + 1));
    assert!(held.ended(T0 + 2000 + HELD_MOST_MS + 1));
    steps.push(step(4, T0 + 3000, RETURN, true, false));
    let given = Episode::new(steps);
    assert!(!given.ended(T0 + 3000 + QUIET_MS));
    assert!(given.ended(T0 + 3000 + QUIET_MS + 1));
}

#[test]
fn a_plain_short_stretch_has_no_signal() {
    assert_eq!(Episode::new(calls(3, true)).signals(), Vec::new());
    assert_eq!(Episode::new(calls(MOST_CALLS, true)).signals(), Vec::new());
    assert_eq!(Episode::new(calls(3, false)).signals(), Vec::new());
}

#[test]
fn more_calls_than_the_limit_is_long() {
    assert_eq!(
        Episode::new(calls(MOST_CALLS + 1, true)).signals(),
        vec![Signal::Long]
    );
}

#[test]
fn the_owner_using_the_browser_is_not_a_call() {
    let mut steps = calls(MOST_CALLS, true);
    steps.push(step(99, T0 + 90_000, TAKEOVER, true, false));
    steps.push(step(100, T0 + 91_000, RETURN, true, false));
    assert_eq!(Episode::new(steps).signals(), vec![Signal::Takeover]);
}

#[test]
fn a_failure_followed_by_a_success_is_a_recovery_and_the_other_order_is_not() {
    let failed_then_worked = vec![
        step(1, T0, RUN, false, false),
        step(2, T0 + 1000, READ, true, false),
    ];
    assert_eq!(
        Episode::new(failed_then_worked).signals(),
        vec![Signal::Recovered]
    );
    let worked_then_failed = vec![
        step(1, T0, RUN, true, false),
        step(2, T0 + 1000, RUN, false, false),
    ];
    assert_eq!(Episode::new(worked_then_failed).signals(), Vec::new());
}

#[test]
fn a_failure_after_the_sites_skill_was_shown_is_a_signal() {
    let missed = vec![step(1, T0, RUN, false, true)];
    assert_eq!(
        Episode::new(missed).signals(),
        vec![Signal::MissedWithSkill]
    );
    let worked = vec![step(1, T0, RUN, true, true)];
    assert_eq!(Episode::new(worked).signals(), Vec::new());
}
