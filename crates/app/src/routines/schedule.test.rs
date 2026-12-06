use jiff::civil::date;
use jiff::tz::offset;
use serde_json::json;

use super::*;
use crate::language::Language;
use crate::words::speak;

fn seoul() -> TimeZone {
    TimeZone::fixed(offset(9))
}

fn at(day: Date, hour: i8, minute: i8) -> Timestamp {
    day.at(hour, minute, 0, 0)
        .to_zoned_datetime(seoul())
        .expect("a time")
        .timestamp()
}

fn ms(day: Date, hour: i8, minute: i8) -> i64 {
    at(day, hour, minute).as_millisecond()
}

fn schedule(value: serde_json::Value) -> Schedule {
    Schedule::parse(&value).expect("a schedule")
}

#[test]
fn several_times_a_day_come_due_one_after_another() {
    let monday = date(2026, 11, 23);
    let twice = schedule(json!({ "at": ["18:00", "08:00"] }));

    assert_eq!(
        twice.last(&seoul(), at(monday, 7, 0)),
        Some(ms(date(2026, 11, 22), 18, 0))
    );
    assert_eq!(
        twice.last(&seoul(), at(monday, 9, 0)),
        Some(ms(monday, 8, 0))
    );
    assert_eq!(
        twice.next(&seoul(), at(monday, 9, 0)),
        Some(ms(monday, 18, 0))
    );
    assert_eq!(
        twice.next(&seoul(), at(monday, 18, 0)),
        Some(ms(date(2026, 11, 24), 8, 0))
    );
}

#[test]
fn weekdays_skip_the_weekend() {
    let friday = date(2026, 11, 27);
    let weekdays = schedule(json!({ "at": "08:00", "days": ["mon", "tue", "wed", "thu", "fri"] }));

    assert_eq!(
        weekdays.next(&seoul(), at(friday, 9, 0)),
        Some(ms(date(2026, 11, 30), 8, 0))
    );
    assert_eq!(
        weekdays.last(&seoul(), at(date(2026, 11, 29), 9, 0)),
        Some(ms(friday, 8, 0))
    );
}

#[test]
fn month_days_include_the_last_day_of_each_month() {
    let monthly = schedule(json!({ "at": "09:00", "month_days": [15, -1] }));

    assert_eq!(
        monthly.next(&seoul(), at(date(2027, 2, 16), 0, 0)),
        Some(ms(date(2027, 2, 28), 9, 0))
    );
    assert_eq!(
        monthly.next(&seoul(), at(date(2027, 2, 28), 10, 0)),
        Some(ms(date(2027, 3, 15), 9, 0))
    );
    let thirty_first = schedule(json!({ "at": "09:00", "month_days": [31] }));
    assert_eq!(
        thirty_first.next(&seoul(), at(date(2027, 4, 1), 0, 0)),
        Some(ms(date(2027, 5, 31), 9, 0))
    );
}

#[test]
fn a_weekday_of_the_month_counts_from_its_start_or_its_end() {
    let second_tuesday =
        schedule(json!({ "at": "10:00", "month_weekday": { "nth": 2, "day": "tue" } }));
    let last_friday =
        schedule(json!({ "at": "17:00", "month_weekday": { "nth": -1, "day": "fri" } }));
    let start = at(date(2026, 12, 1), 0, 0);

    assert_eq!(
        second_tuesday.next(&seoul(), start),
        Some(ms(date(2026, 12, 8), 10, 0))
    );
    assert_eq!(
        last_friday.next(&seoul(), start),
        Some(ms(date(2026, 12, 25), 17, 0))
    );
}

#[test]
fn every_other_week_counts_weeks_from_its_first_day() {
    let fortnightly = schedule(json!({
        "at": "08:00",
        "days": ["mon"],
        "every_weeks": 2,
        "from": "2026-11-23",
    }));

    assert_eq!(
        fortnightly.next(&seoul(), at(date(2026, 11, 22), 0, 0)),
        Some(ms(date(2026, 11, 23), 8, 0))
    );
    assert_eq!(
        fortnightly.next(&seoul(), at(date(2026, 11, 23), 9, 0)),
        Some(ms(date(2026, 12, 7), 8, 0))
    );
}

#[test]
fn every_few_minutes_stays_in_its_window() {
    let market = schedule(json!({
        "every_minutes": 30,
        "between": ["09:00", "15:30"],
        "days": ["mon", "tue", "wed", "thu", "fri"],
    }));
    let monday = date(2026, 11, 23);

    assert_eq!(
        market.next(&seoul(), at(monday, 8, 0)),
        Some(ms(monday, 9, 0))
    );
    assert_eq!(
        market.next(&seoul(), at(monday, 9, 10)),
        Some(ms(monday, 9, 30))
    );
    assert_eq!(
        market.last(&seoul(), at(monday, 15, 45)),
        Some(ms(monday, 15, 30))
    );
    assert_eq!(
        market.next(&seoul(), at(monday, 15, 31)),
        Some(ms(date(2026, 11, 24), 9, 0))
    );
}

#[test]
fn a_schedule_runs_only_between_its_first_and_last_days() {
    let bounded = schedule(json!({ "at": "08:00", "from": "2026-12-01", "until": "2026-12-03" }));

    assert_eq!(
        bounded.next(&seoul(), at(date(2026, 11, 20), 0, 0)),
        Some(ms(date(2026, 12, 1), 8, 0))
    );
    assert_eq!(bounded.last(&seoul(), at(date(2026, 11, 30), 9, 0)), None);
    assert_eq!(bounded.next(&seoul(), at(date(2026, 12, 3), 9, 0)), None);
    assert_eq!(
        bounded.last(&seoul(), at(date(2026, 12, 10), 9, 0)),
        Some(ms(date(2026, 12, 3), 8, 0))
    );
}

#[test]
fn a_one_time_schedule_comes_once() {
    let once = schedule(json!({ "date": "2026-12-24", "at": "14:00" }));

    assert!(once.once());
    assert_eq!(once.last(&seoul(), at(date(2026, 12, 24), 13, 0)), None);
    assert_eq!(
        once.next(&seoul(), at(date(2026, 12, 1), 0, 0)),
        Some(ms(date(2026, 12, 24), 14, 0))
    );
    assert_eq!(once.next(&seoul(), at(date(2026, 12, 24), 15, 0)), None);
}

#[test]
fn a_schedule_reads_back_from_what_it_writes() {
    for value in [
        json!({ "date": "2026-12-24", "at": "14:00" }),
        json!({ "at": ["08:00"] }),
        json!({ "at": ["08:00", "20:00"], "days": ["sat", "sun"] }),
        json!({ "at": ["09:00"], "month_days": [1, -1] }),
        json!({ "at": ["10:00"], "month_weekday": { "nth": -1, "day": "fri" } }),
        json!({ "at": ["08:00"], "days": ["mon"], "every_weeks": 2, "from": "2026-11-23" }),
        json!({ "every_minutes": 15, "between": ["09:00", "15:30"], "until": "2027-01-31" }),
    ] {
        let read = schedule(value.clone());
        assert_eq!(read.to_json(), value);
        assert_eq!(schedule(read.to_json()), read);
    }
}

#[test]
fn what_is_wrong_with_a_schedule_is_said() {
    let wrong = |value: serde_json::Value| Schedule::parse(&value).expect_err("refused");

    assert!(wrong(json!({ "at": "8am" })).contains("HH:MM"));
    assert!(wrong(json!({ "at": "08:00", "when": 1 })).contains("`schedule.when` is not a field"));
    assert!(wrong(json!({ "at": "08:00", "days": ["mon"], "month_days": [1] })).contains("one of"));
    assert!(wrong(json!({ "at": "08:00", "days": ["mon"], "every_weeks": 2 })).contains("`from`"));
    assert!(
        wrong(json!({ "at": "08:00", "month_days": [1], "every_weeks": 2, "from": "2026-11-23" }))
            .contains("`days` only")
    );
    assert!(wrong(json!({ "every_minutes": 0 })).contains("from 1"));
    assert!(wrong(json!({ "every_minutes": 30, "at": "08:00" })).contains("does not go with"));
    assert!(
        wrong(json!({ "every_minutes": 30, "between": ["15:00", "09:00"] })).contains("ends after")
    );
    assert!(wrong(json!({ "date": "2026-12-24", "at": ["08:00", "09:00"] })).contains("one time"));
    assert!(
        wrong(json!({ "at": "08:00", "from": "2026-12-03", "until": "2026-12-01" }))
            .contains("before")
    );
    assert!(wrong(json!({ "at": "08:00", "month_days": [32] })).contains("1 to 31"));
}

#[test]
fn a_schedule_reads_the_way_the_owner_would_say_it() {
    speak(Language::Korean);
    assert_eq!(schedule(json!({ "at": "08:00" })).said(), "매일 오전 8:00");
    assert_eq!(
        schedule(json!({ "at": ["08:00", "18:30"], "days": ["mon", "tue", "wed", "thu", "fri"] }))
            .said(),
        "평일 오전 8:00, 오후 6:30"
    );
    assert_eq!(
        schedule(json!({ "at": "09:00", "month_days": [1, -1] })).said(),
        "매월 1일, 말일 오전 9:00"
    );
    assert_eq!(
        schedule(json!({ "at": "10:00", "month_weekday": { "nth": 2, "day": "tue" } })).said(),
        "매월 둘째 화요일 오전 10:00"
    );
    assert_eq!(
        schedule(json!({ "every_minutes": 60, "between": ["09:00", "15:30"] })).said(),
        "오전 9:00부터 오후 3:30까지 1시간마다"
    );
    assert_eq!(
        schedule(json!({ "date": "2026-12-24", "at": "14:00" })).said(),
        "2026년 12월 24일 오후 2:00 한 번"
    );

    speak(Language::English);
    assert_eq!(
        schedule(
            json!({ "at": "08:00", "days": ["mon", "wed"], "every_weeks": 2, "from": "2026-11-23" })
        )
        .said(),
        "Every 2 weeks on Mon, Wed, 8:00 AM"
    );
    assert_eq!(
        schedule(json!({ "every_minutes": 15, "until": "2027-01-31" })).said(),
        "every 15 minutes, until Jan 31, 2027"
    );
    speak(Language::Korean);
}
