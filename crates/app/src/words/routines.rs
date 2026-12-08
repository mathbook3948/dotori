use jiff::civil::Date;
use jiff::civil::Weekday;

use crate::window::identity::Particle;
use crate::window::identity::called;

/// Strings of routines and the times they run.
#[derive(Debug)]
pub(crate) struct Routines {
    pub(crate) title: &'static str,
    /// What a routine is, under the title, which names the assistant.
    pub(crate) caption: fn() -> String,
    /// Where the time zone is set, as the words before the link, the link and the words after.
    pub(crate) zone_moved: [&'static str; 3],
    /// The title of the part while there is no routine.
    pub(crate) empty: &'static str,
    /// Under that title: how to make one.
    pub(crate) empty_hint: &'static str,
    pub(crate) remove: &'static str,
    /// The names of the routines table's columns: the routine, its next run, and its switch.
    pub(crate) routine_column: &'static str,
    pub(crate) next_column: &'static str,
    pub(crate) on_column: &'static str,
    /// Where a routine also sends its results, from the name of the connection.
    pub(crate) sent_to: fn(&str) -> String,
    /// What the mark of a routine that runs a check before it wakes the model means.
    pub(crate) checks: &'static str,
    /// Why the last check of a routine failed, from the error.
    pub(crate) check_failed: fn(&str) -> String,
    /// A routine's file that cannot be read, from its name.
    pub(crate) broken: fn(&str) -> String,
    pub(crate) every_day: &'static str,
    pub(crate) weekdays: &'static str,
    pub(crate) weekend: &'static str,
    /// The short name of a weekday, as a list of the days a routine runs shows it.
    pub(crate) weekday_short: fn(Weekday) -> &'static str,
    /// A routine that runs once, on that day at that time.
    pub(crate) once: fn(Date, &str) -> String,
    /// A routine on days of each month, from 1 to 31 with -1 for the last day.
    pub(crate) month_days: fn(&[i8]) -> String,
    /// A routine on one weekday of each month, the first to the fifth or with -1 the last.
    pub(crate) month_weekday: fn(i8, Weekday) -> String,
    /// A routine every so many weeks, on the days said.
    pub(crate) every_weeks: fn(u8, &str) -> String,
    /// A routine that repeats every so many minutes.
    pub(crate) every_minutes: fn(u16) -> String,
    /// The part of a day a repeating routine runs in, from the start to the end.
    pub(crate) between: fn(&str, &str) -> String,
    /// The last day a routine runs.
    pub(crate) until: fn(Date) -> String,
    /// What goes between the parts of when a routine runs.
    pub(crate) separator: &'static str,
    pub(crate) today: &'static str,
    pub(crate) yesterday: &'static str,
    pub(crate) tomorrow: &'static str,
    /// A day in a few words, as when a routine runs next.
    pub(crate) short_day: fn(Date) -> String,
    /// The line above the first message of a day in this year.
    pub(crate) day_this_year: fn(Date) -> String,
    /// The line above the first message of a day in another year.
    pub(crate) day_other_year: fn(Date) -> String,
    /// The time a message was said, from the hour from 0 to 23 and the minute.
    pub(crate) clock: fn(i8, i8) -> String,
    /// The same time with the half of the day set apart from the hour and its minute, in the
    /// order the language reads them, for a place that draws the parts differently.
    pub(crate) clock_apart: fn(i8, i8) -> ClockApart,
    /// Who says a routine's task when it comes due, as the conversation shows the sender.
    pub(crate) sender: &'static str,
    /// What dotori says when it paused a routine whose check failed so many times in a row.
    pub(crate) stopped: fn(&str, i64) -> String,
}

const KOREAN_HALVES: [&str; 2] = ["오전", "오후"];
const ENGLISH_HALVES: [&str; 2] = ["AM", "PM"];

/// A time in three parts read in order: what comes before the hour, the hour with its minute,
/// and what comes after it. One of `before` and `after` holds the half of the day and the other
/// is empty.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ClockApart {
    pub(crate) before: &'static str,
    pub(crate) face: String,
    pub(crate) after: &'static str,
}

impl ClockApart {
    fn joined(self) -> String {
        [self.before, &self.face, self.after]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn twelve(hour: i8, minute: i8, halves: [&'static str; 2], half_first: bool) -> ClockApart {
    let face = match hour % 12 {
        0 => 12,
        other => other,
    };
    let half = halves[usize::from(hour >= 12)];
    let (before, after) = if half_first { (half, "") } else { ("", half) };
    ClockApart {
        before,
        face: format!("{face}:{minute:02}"),
        after,
    }
}

fn korean_weekday(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "월",
        Weekday::Tuesday => "화",
        Weekday::Wednesday => "수",
        Weekday::Thursday => "목",
        Weekday::Friday => "금",
        Weekday::Saturday => "토",
        Weekday::Sunday => "일",
    }
}

fn english_weekday(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

fn english_ordinal(day: i64) -> String {
    let suffix = match (day % 10, day % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{day}{suffix}")
}

fn english_month(month: i8) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    }
}

pub(crate) const KOREAN: Routines = Routines {
    title: "루틴",
    caption: || {
        format!(
            "정해 둔 시간에 {} 알아서 하는 일이에요. 결과는 채팅창에 보이고, 루틴마다 정한 곳에도 보내요.",
            called(Particle::Subject)
        )
    },
    zone_moved: ["시간대를 바꾸려면 설정의", "일반", "을 열어 보세요."],
    empty: "아직 루틴이 없어요",
    empty_hint: "채팅창에서 \"평일 아침 8시에 오늘 일정 알려 줘\"처럼 부탁해 보세요.",
    remove: "지우기",
    routine_column: "루틴",
    next_column: "다음 실행",
    on_column: "켜기",
    sent_to: |name| format!("{name}에도 보내요"),
    checks: "조건을 스크립트로 확인한 뒤에 실행해요",
    check_failed: |error| format!("마지막 확인이 실패했어요: {error}"),
    broken: |key| format!("routines/{key}.js 파일을 읽지 못했어요"),
    every_day: "매일",
    weekdays: "평일",
    weekend: "주말",
    weekday_short: korean_weekday,
    once: |day, at| {
        format!(
            "{}년 {}월 {}일 {at} 한 번",
            day.year(),
            day.month(),
            day.day()
        )
    },
    month_days: |days| {
        let days: Vec<String> = days
            .iter()
            .map(|day| match day {
                -1 => String::from("말일"),
                day => format!("{day}일"),
            })
            .collect();
        format!("매월 {}", days.join(", "))
    },
    month_weekday: |nth, day| {
        let nth = match nth {
            1 => "첫째",
            2 => "둘째",
            3 => "셋째",
            4 => "넷째",
            5 => "다섯째",
            _ => "마지막",
        };
        format!("매월 {nth} {}요일", korean_weekday(day))
    },
    every_weeks: |weeks, days| format!("{weeks}주마다 {days}"),
    every_minutes: |minutes| {
        if minutes % 60 == 0 {
            format!("{}시간마다", minutes / 60)
        } else {
            format!("{minutes}분마다")
        }
    },
    between: |start, end| format!("{start}부터 {end}까지"),
    until: |day| format!("{}년 {}월 {}일까지", day.year(), day.month(), day.day()),
    separator: " ",
    today: "오늘",
    yesterday: "어제",
    tomorrow: "내일",
    short_day: |day| format!("{}월 {}일", day.month(), day.day()),
    day_this_year: |day| {
        format!(
            "{}월 {}일 {}요일",
            day.month(),
            day.day(),
            korean_weekday(day.weekday())
        )
    },
    day_other_year: |day| {
        format!(
            "{}년 {}월 {}일 {}요일",
            day.year(),
            day.month(),
            day.day(),
            korean_weekday(day.weekday())
        )
    },
    clock: |hour, minute| twelve(hour, minute, KOREAN_HALVES, true).joined(),
    clock_apart: |hour, minute| twelve(hour, minute, KOREAN_HALVES, true),
    sender: "예약",
    stopped: |name, times| {
        format!(
            "\"{name}\" 루틴의 확인 스크립트가 {times}번 연달아 실패해서 루틴을 멈췄어요. 설정의 루틴에서 이유를 보고 다시 켜 보세요."
        )
    },
};

pub(crate) const ENGLISH: Routines = Routines {
    title: "Routines",
    caption: || {
        String::from(
            "Things I do on my own at set times. You'll see the results in the chat, and each routine can send them elsewhere too.",
        )
    },
    zone_moved: ["Change the time zone in the settings under", "General", "."],
    empty: "No routines yet",
    empty_hint: "Ask me in the chat, like \"Every weekday at 8 AM, tell me what's on today.\"",
    remove: "Remove",
    routine_column: "Routine",
    next_column: "Next run",
    on_column: "On",
    sent_to: |name| format!("Also sent to {name}"),
    checks: "Runs only when its check script says so",
    check_failed: |error| format!("The last check failed: {error}"),
    broken: |key| format!("Couldn't read routines/{key}.js"),
    every_day: "Every day",
    weekdays: "Weekdays",
    weekend: "Weekends",
    weekday_short: |day| match day {
        Weekday::Monday => "Mon",
        Weekday::Tuesday => "Tue",
        Weekday::Wednesday => "Wed",
        Weekday::Thursday => "Thu",
        Weekday::Friday => "Fri",
        Weekday::Saturday => "Sat",
        Weekday::Sunday => "Sun",
    },
    once: |day, at| {
        format!(
            "Once on {} {}, {} at {at}",
            &english_month(day.month())[..3],
            day.day(),
            day.year()
        )
    },
    month_days: |days| {
        let days: Vec<String> = days
            .iter()
            .map(|day| match day {
                -1 => String::from("last day"),
                day => english_ordinal(i64::from(*day)),
            })
            .collect();
        format!("Monthly on the {}", days.join(", "))
    },
    month_weekday: |nth, day| {
        let nth = match nth {
            1 => "first",
            2 => "second",
            3 => "third",
            4 => "fourth",
            5 => "fifth",
            _ => "last",
        };
        format!("The {nth} {} of each month", english_weekday(day))
    },
    every_weeks: |weeks, days| format!("Every {weeks} weeks on {days}"),
    every_minutes: |minutes| match minutes {
        60 => String::from("every hour"),
        minutes if minutes % 60 == 0 => format!("every {} hours", minutes / 60),
        1 => String::from("every minute"),
        minutes => format!("every {minutes} minutes"),
    },
    between: |start, end| format!("from {start} to {end}"),
    until: |day| {
        format!(
            "until {} {}, {}",
            &english_month(day.month())[..3],
            day.day(),
            day.year()
        )
    },
    separator: ", ",
    today: "Today",
    yesterday: "Yesterday",
    tomorrow: "Tomorrow",
    short_day: |day| format!("{} {}", &english_month(day.month())[..3], day.day()),
    day_this_year: |day| {
        format!(
            "{}, {} {}",
            english_weekday(day.weekday()),
            english_month(day.month()),
            day.day()
        )
    },
    day_other_year: |day| {
        format!(
            "{}, {} {}, {}",
            english_weekday(day.weekday()),
            english_month(day.month()),
            day.day(),
            day.year()
        )
    },
    clock: |hour, minute| twelve(hour, minute, ENGLISH_HALVES, false).joined(),
    clock_apart: |hour, minute| twelve(hour, minute, ENGLISH_HALVES, false),
    sender: "Schedule",
    stopped: |name, times| {
        format!(
            "The check of the \"{name}\" routine failed {times} times in a row, so I paused it. See why and turn it back on in Settings, under Routines."
        )
    },
};
