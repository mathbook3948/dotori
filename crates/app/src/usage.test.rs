use std::collections::HashSet;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use jiff::civil::date;

use super::*;

static NEXT: AtomicU64 = AtomicU64::new(0);

fn kept() -> Arc<Usage> {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder = std::env::temp_dir().join(format!("dotori-usage-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    Usage::new(folder.join("usage.sqlite3"))
}

fn tokens(input: u64, cache_read: u64, cache_write: u64, output: u64) -> Tokens {
    Tokens {
        input,
        cache_read,
        cache_write,
        output,
    }
}

fn seoul(hour: i8, minute: i8) -> ZonedDateTime {
    date(2026, 12, 18)
        .at(hour, minute, 0, 0)
        .in_tz("Asia/Seoul")
        .expect("a time")
}

fn ms(at: &ZonedDateTime) -> i64 {
    at.timestamp().as_millisecond()
}

fn row(counter: i64, at: &ZonedDateTime, model: &str, work: Work, sum: Sum) -> Row {
    let at = ms(at);
    Row {
        counter,
        hour_ms: at - at.rem_euclid(QUARTER_MS),
        model: model.to_owned(),
        work: work.name().to_owned(),
        calls: sum.calls,
        input: sum.input,
        cache_read: sum.cache_read,
        cache_write: sum.cache_write,
        output: sum.output,
    }
}

fn sum(input: u64, output: u64) -> Sum {
    Sum {
        calls: 1,
        input,
        output,
        ..Sum::default()
    }
}

#[test]
fn calls_in_one_quarter_hour_add_up_and_other_quarters_stay_apart() {
    let usage = kept();
    let at = ms(&seoul(10, 5));
    usage
        .add(at, "claude-sonnet-5-6", Work::Reply, tokens(10, 900, 50, 5))
        .expect("counted");
    usage
        .add(
            at + 4 * 60 * 1000,
            "claude-sonnet-5-6",
            Work::Reply,
            tokens(3, 100, 0, 2),
        )
        .expect("counted");
    usage
        .add(
            at + QUARTER_MS,
            "claude-sonnet-5-6",
            Work::Reply,
            tokens(1, 0, 0, 1),
        )
        .expect("counted");

    let mut rows = usage.since(i64::MIN).expect("rows");
    rows.sort_by_key(|row| row.hour_ms);

    assert_eq!(rows.len(), 2);
    assert_eq!(
        (
            rows[0].calls,
            rows[0].input,
            rows[0].cache_read,
            rows[0].cache_write,
            rows[0].output
        ),
        (2, 13, 1000, 50, 7)
    );
    assert_eq!((rows[1].calls, rows[1].input), (1, 1));
}

#[test]
fn rows_from_another_pc_keep_the_larger_counts_however_they_arrive() {
    let here = kept();
    let there = kept();
    let at = ms(&seoul(9, 0));
    there
        .add(at, "gpt-6", Work::Task, tokens(5, 0, 0, 1))
        .expect("counted");
    let early = there.since(i64::MIN).expect("rows");
    there
        .add(at, "gpt-6", Work::Task, tokens(5, 0, 0, 1))
        .expect("counted");
    let late = there.since(i64::MIN).expect("rows");

    here.take(&late).expect("taken");
    here.take(&early).expect("taken");
    here.take(&late).expect("taken");

    assert_eq!(here.since(i64::MIN).expect("rows"), late);
}

#[test]
fn a_pc_whose_file_was_lost_counts_apart_from_the_past_it_gets_back() {
    let lost = kept();
    let at = ms(&seoul(9, 0));
    lost.add(at, "m", Work::Reply, tokens(100, 0, 0, 10))
        .expect("counted");
    let past = lost.since(i64::MIN).expect("rows");
    let fresh = kept();
    fresh
        .add(at, "m", Work::Reply, tokens(1, 0, 0, 1))
        .expect("counted");

    fresh.take(&past).expect("taken");
    let (grown, _) = fresh.grown_after(0).expect("grown");
    let report = report(
        &fresh.since(i64::MIN).expect("rows"),
        Span::All,
        &seoul(12, 0),
    );

    assert_eq!(report.total.calls, 2);
    assert_eq!(report.total.input, 101);
    assert_eq!(grown.len(), 1);
    assert_ne!(grown[0].counter, past[0].counter);
}

#[test]
fn only_this_pcs_rows_that_grew_go_out_again() {
    let usage = kept();
    let at = ms(&seoul(9, 0));
    usage
        .add(at, "m", Work::Reply, tokens(1, 0, 0, 1))
        .expect("counted");
    let (first, sent) = usage.grown_after(0).expect("grown");
    usage
        .take(&[row(2, &seoul(9, 0), "m", Work::Reply, sum(4, 4))])
        .expect("taken");
    let (nothing, _) = usage.grown_after(sent).expect("grown");
    usage
        .add(at + QUARTER_MS, "m", Work::Summary, tokens(2, 0, 0, 2))
        .expect("counted");
    let (next, _) = usage.grown_after(sent).expect("grown");

    assert_eq!(first.len(), 1);
    assert!(nothing.is_empty());
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].work, "summary");
    assert_eq!(next[0].counter, first[0].counter);
}

#[test]
fn a_row_counted_while_the_grown_ones_are_read_still_goes_out() {
    const CALLS: i64 = 1500;
    let usage = kept();
    let counting = Arc::clone(&usage);
    let counted = std::thread::spawn(move || {
        for hour in 0..CALLS {
            counting
                .add(hour * QUARTER_MS, "m", Work::Reply, tokens(1, 0, 0, 1))
                .expect("counted");
        }
    });
    let mut sent = 0;
    let mut out = HashSet::new();
    let mut read = |sent: &mut i64| {
        let (rows, last) = usage.grown_after(*sent).expect("read");
        out.extend(rows.into_iter().map(|row| row.hour_ms));
        *sent = last;
    };
    while !counted.is_finished() {
        read(&mut sent);
    }
    counted.join().expect("joined");
    read(&mut sent);

    assert_eq!(out.len(), usize::try_from(CALLS).expect("fits"));
}

#[test]
fn today_sums_every_pc_by_model_and_work_with_a_bar_for_each_hour_so_far() {
    let now = seoul(15, 30);
    let rows = [
        row(1, &seoul(9, 10), "small", Work::Task, sum(10, 1)),
        row(2, &seoul(9, 40), "big", Work::Reply, sum(100, 20)),
        row(1, &seoul(15, 5), "big", Work::Reply, sum(50, 5)),
        row(
            1,
            &seoul(0, 0)
                .checked_sub(jiff::Span::new().hours(1))
                .expect("a time"),
            "big",
            Work::Reply,
            sum(999, 999),
        ),
    ];

    let report = report(&rows, Span::Today, &now);

    assert_eq!(report.total.input, 160);
    assert_eq!(report.total.output, 26);
    assert_eq!(report.total.calls, 3);
    assert_eq!(
        report
            .models
            .iter()
            .map(|(model, sum)| (model.as_str(), sum.tokens()))
            .collect::<Vec<_>>(),
        [("big", 175), ("small", 11)]
    );
    assert_eq!(
        report
            .works
            .iter()
            .map(|(work, sum)| (*work, sum.tokens()))
            .collect::<Vec<_>>(),
        [(Work::Reply, 175), (Work::Task, 11)]
    );
    assert_eq!(report.bars.len(), 16);
    assert_eq!(report.bars[9].tokens, 131);
    assert_eq!(report.bars[15].tokens, 55);
    assert_eq!(report.bars.iter().map(|bar| bar.tokens).sum::<u64>(), 186);
}

#[test]
fn a_zone_half_an_hour_off_counts_a_call_in_the_day_and_hour_it_was_made() {
    let kolkata = |day: i8, hour: i8, minute: i8| {
        date(2026, 12, day)
            .at(hour, minute, 0, 0)
            .in_tz("Asia/Kolkata")
            .expect("a time")
    };
    let usage = kept();
    for (at, input) in [
        (kolkata(17, 23, 50), 1),
        (kolkata(18, 0, 10), 10),
        (kolkata(18, 9, 20), 100),
        (kolkata(18, 9, 40), 1000),
    ] {
        usage
            .add(ms(&at), "m", Work::Reply, tokens(input, 0, 0, 0))
            .expect("counted");
    }

    let report = report(
        &usage.since(i64::MIN).expect("read"),
        Span::Today,
        &kolkata(18, 10, 5),
    );

    assert_eq!(report.total.input, 1110);
    assert_eq!(report.bars[0].tokens, 10);
    assert_eq!(report.bars[9].tokens, 1100);
    assert_eq!(report.bars[8].tokens, 0);
}

#[test]
fn a_week_has_a_bar_for_each_of_its_seven_days_in_the_owners_zone() {
    let now = seoul(8, 0);
    let six_days_ago = seoul(0, 30)
        .checked_sub(jiff::Span::new().days(6))
        .expect("a time");
    let rows = [
        row(1, &six_days_ago, "m", Work::Reply, sum(7, 0)),
        row(1, &seoul(7, 0), "m", Work::Reply, sum(3, 0)),
    ];

    let report = report(&rows, Span::Week, &now);

    assert_eq!(report.bars.len(), 7);
    assert_eq!(report.bars[0].start.date(), date(2026, 12, 12));
    assert_eq!(report.bars[0].tokens, 7);
    assert_eq!(report.bars[6].tokens, 3);
}

#[test]
fn all_starts_at_the_month_of_the_first_row() {
    let now = seoul(8, 0);
    let first = date(2026, 10, 3)
        .at(12, 0, 0, 0)
        .in_tz("Asia/Seoul")
        .expect("a time");
    let rows = [row(1, &first, "m", Work::Reply, sum(1, 1))];

    let report = report(&rows, Span::All, &now);

    assert_eq!(
        report
            .bars
            .iter()
            .map(|bar| bar.start.date())
            .collect::<Vec<_>>(),
        [date(2026, 10, 1), date(2026, 11, 1), date(2026, 12, 1)]
    );
    assert_eq!(report.bars[0].tokens, 2);
}

#[test]
fn nothing_used_reports_nothing() {
    let report = report(&[], Span::Month, &seoul(8, 0));

    assert_eq!(report.total, Sum::default());
    assert!(report.models.is_empty());
    assert_eq!(report.bars.len(), 30);
}

#[test]
fn every_older_format_moves_to_this_one() {
    let formats = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/usage");

    dotori_connectors::versioned::frozen(&formats, SCHEMA, UPGRADES).expect("every format moves");
}
