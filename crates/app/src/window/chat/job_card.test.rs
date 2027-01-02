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
        no_model: false,
        limit: None,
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
        Going::Running(resumed.clone())
    );
    let away = JobNow {
        away: true,
        ..resumed
    };
    let going = Going::of(Some(&away), Some(end));
    assert_eq!(going, Going::Away(away));
    assert_eq!(going.said(true), words().chat.job_away);
    assert_eq!(going.took(99_000), None, "no time is counted for it");
    assert!(going.stoppable());
}

#[test]
fn a_stopped_job_reads_muted_and_only_active_jobs_are_stoppable() {
    let (theme, _) = crate::window::theme::named("acorn").expect("acorn");
    let chat = &words().chat;
    let now = JobNow {
        id: String::from("j"),
        started: 1_000,
        ..JobNow::default()
    };
    let running = Going::Running(now.clone());
    assert!(Going::Waiting.stoppable());
    assert!(running.stoppable());
    assert_eq!(running.said(true), chat.job_stopping);

    let stopped = Going::Ended(
        Some(now.clone()),
        JobEnd {
            at: 2_000,
            finished: false,
            stopped: true,
            no_model: false,
            limit: None,
        },
    );
    assert!(!stopped.stoppable());
    assert_eq!(stopped.said(false), chat.job_stopped);
    assert_eq!(stopped.tone(&theme), theme.muted);

    let failed = Going::Ended(
        Some(now),
        JobEnd {
            at: 2_000,
            finished: false,
            stopped: false,
            no_model: false,
            limit: None,
        },
    );
    assert!(!failed.stoppable());
    assert_eq!(failed.said(false), chat.job_failed);
    assert_eq!(failed.tone(&theme), theme.danger);
}

#[test]
fn a_usage_limit_says_when_it_resets_until_it_did() {
    let zone = TimeZone::UTC;
    let chat = &words().chat;
    let clock = words().routines.clock;
    let now = 1_700_000_000_000;
    let hour = 3_600_000;
    let said = |resets| {
        let end = JobEnd {
            at: now,
            finished: false,
            stopped: false,
            no_model: false,
            limit: Some(dotori_link::window::JobLimit { resets }),
        };
        ended(&end, now, &zone)
    };
    assert_eq!(said(None), chat.job_limited);
    assert_eq!(said(Some(now)), chat.job_limited);
    assert_eq!(
        said(Some(now + hour)),
        (chat.job_limited_today)(&clock(23, 13))
    );
    assert_eq!(
        said(Some(now + 2 * hour)),
        (chat.job_limited_tomorrow)(&clock(0, 13))
    );
    let day = (words().routines.short_day)(jiff::civil::date(2023, 11, 16));
    assert_eq!(
        said(Some(now + 48 * hour)),
        (chat.job_limited_on)(&day, &clock(22, 13))
    );
}

#[test]
fn a_missing_model_says_what_to_change() {
    let end = crate::delegated::end(
        5,
        &dotori_core::sub_session::SubSessionOutcome::NoModel(String::from("gone")),
    );
    let said = ended(&end, 9, &TimeZone::UTC);
    assert_eq!(said, words().chat.job_no_model);
}
