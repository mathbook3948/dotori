use super::*;

#[test]
fn waits_double_within_their_upper_half_and_stop_at_the_most() {
    let mut backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(8));
    let bounds = [
        (500, 1000),
        (1000, 2000),
        (2000, 4000),
        (4000, 8000),
        (4000, 8000),
    ];
    for (low, high) in bounds {
        let wait = backoff.step(None);
        assert!(
            wait >= Duration::from_millis(low) && wait <= Duration::from_millis(high),
            "{wait:?} is outside {low}..={high} ms"
        );
    }
}

#[test]
fn waits_are_spread_so_channels_do_not_come_back_together() {
    let waits: std::collections::HashSet<Duration> = (0..20)
        .map(|_| Backoff::new(Duration::from_secs(60), Duration::from_secs(60)).step(None))
        .collect();
    assert!(waits.len() > 1, "{waits:?}");
}

#[test]
fn a_wait_the_service_names_is_kept_up_to_the_most_and_a_reset_starts_over() {
    let mut backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(60));
    assert_eq!(
        backoff.step(Some(Duration::from_secs(5))),
        Duration::from_secs(5)
    );
    assert_eq!(
        backoff.step(Some(Duration::from_secs(600))),
        Duration::from_secs(60)
    );
    backoff.reset();
    assert!(backoff.step(None) <= Duration::from_secs(1));
}
