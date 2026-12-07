//! When a routine comes due. A schedule is one of three shapes: once, on certain days at certain
//! times, or every so many minutes. A routine's file keeps it as the JSON `schedule` field of its
//! `meta`, which [`Schedule::parse`] reads and [`Schedule::to_json`] writes.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::civil::Weekday;
use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;

use crate::words::words;

const DAYS: [(&str, Weekday); 7] = [
    ("mon", Weekday::Monday),
    ("tue", Weekday::Tuesday),
    ("wed", Weekday::Wednesday),
    ("thu", Weekday::Thursday),
    ("fri", Weekday::Friday),
    ("sat", Weekday::Saturday),
    ("sun", Weekday::Sunday),
];
const EVERY_DAY: u8 = 0b111_1111;
const WEEKDAYS: u8 = 0b001_1111;
const WEEKEND: u8 = 0b110_0000;
const MAX_TIMES: usize = 24;
const MAX_WEEKS: u8 = 4;
const MAX_MINUTES: u16 = 12 * 60;
const SEARCH_DAYS: i32 = 400;

/// A time of day, from 00:00 to 23:59.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Clock {
    pub(crate) hour: i8,
    pub(crate) minute: i8,
}

impl Clock {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (hour, minute) = text.trim().split_once(':')?;
        if hour.len() != 2 || minute.len() != 2 {
            return None;
        }
        let hour: i8 = hour.parse().ok()?;
        let minute: i8 = minute.parse().ok()?;
        ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some(Self { hour, minute })
    }

    fn minutes(self) -> i32 {
        i32::from(self.hour) * 60 + i32::from(self.minute)
    }

    fn from_minutes(minutes: i32) -> Self {
        Self {
            hour: i8::try_from(minutes / 60).unwrap_or(23),
            minute: i8::try_from(minutes % 60).unwrap_or(59),
        }
    }

    fn text(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    fn said(self) -> String {
        (words().routines.clock)(self.hour, self.minute)
    }
}

/// Which days a routine on certain days runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Days {
    /// A bit for each weekday from Monday. All seven mean every day.
    Week(u8),
    /// Days of the month, from 1 to 31, with -1 for the last day. A month without the day skips it.
    Month(Vec<i8>),
    /// One weekday of each month: the first to the fifth, or with -1 the last.
    Nth { nth: i8, day: Weekday },
}

/// When a routine runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Schedule {
    Once {
        date: Date,
        at: Clock,
    },
    On {
        at: Vec<Clock>,
        days: Days,
        every_weeks: u8,
        from: Option<Date>,
        until: Option<Date>,
    },
    Every {
        minutes: u16,
        between: Option<(Clock, Clock)>,
        weekdays: u8,
        from: Option<Date>,
        until: Option<Date>,
    },
}

impl Schedule {
    /// Reads a schedule as a routine's `meta` keeps it, saying what is wrong in words the model
    /// can act on.
    pub(crate) fn parse(value: &Value) -> Result<Self, String> {
        let Some(fields) = value.as_object() else {
            return Err(String::from("`schedule` is an object"));
        };
        let known = [
            "date",
            "at",
            "days",
            "month_days",
            "month_weekday",
            "every_weeks",
            "every_minutes",
            "between",
            "from",
            "until",
        ];
        if let Some(unknown) = fields.keys().find(|key| !known.contains(&key.as_str())) {
            return Err(format!(
                "`schedule.{unknown}` is not a field; use {}",
                known.join(", ")
            ));
        }
        let from = date_field(value, "from")?;
        let until = date_field(value, "until")?;
        if let (Some(from), Some(until)) = (from, until)
            && until < from
        {
            return Err(String::from("`schedule.until` is before `schedule.from`"));
        }
        if let Some(minutes) = value.get("every_minutes") {
            return Self::every(value, minutes, from, until);
        }
        let at = times(value.get("at"))?;
        if let Some(date) = date_field(value, "date")? {
            let [at] = at.as_slice() else {
                return Err(String::from(
                    "a schedule with `date` happens once, so `at` is one time",
                ));
            };
            if fields.len() > 2 {
                return Err(String::from(
                    "a schedule with `date` has only `date` and `at`",
                ));
            }
            return Ok(Self::Once { date, at: *at });
        }
        let ways = ["days", "month_days", "month_weekday"]
            .iter()
            .filter(|key| fields.contains_key(**key))
            .count();
        if ways > 1 {
            return Err(String::from(
                "give one of `days`, `month_days` or `month_weekday`",
            ));
        }
        let days = if let Some(month_days) = value.get("month_days") {
            Days::Month(month_days_field(month_days)?)
        } else if let Some(nth) = value.get("month_weekday") {
            nth_field(nth)?
        } else {
            Days::Week(weekdays(value.get("days"))?)
        };
        let every_weeks = match value.get("every_weeks") {
            None => 1,
            Some(weeks) => weeks
                .as_u64()
                .and_then(|weeks| u8::try_from(weeks).ok())
                .filter(|weeks| (1..=MAX_WEEKS).contains(weeks))
                .ok_or(format!(
                    "`schedule.every_weeks` is a whole number from 1 to {MAX_WEEKS}"
                ))?,
        };
        if every_weeks > 1 {
            if !matches!(days, Days::Week(_)) {
                return Err(String::from("`every_weeks` goes with `days` only"));
            }
            if from.is_none() {
                return Err(String::from(
                    "`every_weeks` needs `from`, the first day, to count weeks from",
                ));
            }
        }
        Ok(Self::On {
            at,
            days,
            every_weeks,
            from,
            until,
        })
    }

    fn every(
        value: &Value,
        minutes: &Value,
        from: Option<Date>,
        until: Option<Date>,
    ) -> Result<Self, String> {
        let minutes = minutes
            .as_u64()
            .and_then(|minutes| u16::try_from(minutes).ok())
            .filter(|minutes| (1..=MAX_MINUTES).contains(minutes))
            .ok_or(format!(
                "`schedule.every_minutes` is a whole number from 1 to {MAX_MINUTES}"
            ))?;
        for key in ["date", "at", "month_days", "month_weekday", "every_weeks"] {
            if value.get(key).is_some() {
                return Err(format!("`{key}` does not go with `every_minutes`"));
            }
        }
        let between = match value.get("between") {
            None => None,
            Some(between) => {
                let wrong = || {
                    String::from("`schedule.between` is two times, such as [\"09:00\", \"15:30\"]")
                };
                let ends: Vec<Clock> = between
                    .as_array()
                    .ok_or_else(wrong)?
                    .iter()
                    .map(|end| end.as_str().and_then(Clock::parse).ok_or_else(wrong))
                    .collect::<Result<_, _>>()?;
                let [start, end] = ends.as_slice() else {
                    return Err(wrong());
                };
                if end <= start {
                    return Err(String::from(
                        "`schedule.between` ends after it starts, on the same day",
                    ));
                }
                Some((*start, *end))
            }
        };
        Ok(Self::Every {
            minutes,
            between,
            weekdays: weekdays(value.get("days"))?,
            from,
            until,
        })
    }

    /// The schedule as a routine's `meta` keeps it.
    pub(crate) fn to_json(&self) -> Value {
        let mut fields = serde_json::Map::new();
        let mut set = |key: &str, value: Value| {
            fields.insert(key.to_owned(), value);
        };
        match self {
            Self::Once { date, at } => {
                set("date", json!(date.to_string()));
                set("at", json!(at.text()));
            }
            Self::On {
                at,
                days,
                every_weeks,
                from,
                until,
            } => {
                set(
                    "at",
                    Value::Array(at.iter().map(|at| json!(at.text())).collect()),
                );
                match days {
                    Days::Week(EVERY_DAY) => {}
                    Days::Week(bits) => set("days", day_names(*bits)),
                    Days::Month(days) => set("month_days", json!(days)),
                    Days::Nth { nth, day } => set(
                        "month_weekday",
                        json!({ "nth": nth, "day": day_name(*day) }),
                    ),
                }
                if *every_weeks > 1 {
                    set("every_weeks", json!(every_weeks));
                }
                ends(&mut set, *from, *until);
            }
            Self::Every {
                minutes,
                between,
                weekdays,
                from,
                until,
            } => {
                set("every_minutes", json!(minutes));
                if let Some((start, end)) = between {
                    set("between", json!([start.text(), end.text()]));
                }
                if *weekdays != EVERY_DAY {
                    set("days", day_names(*weekdays));
                }
                ends(&mut set, *from, *until);
            }
        }
        Value::Object(fields)
    }

    /// Whether it happens only once.
    pub(crate) fn once(&self) -> bool {
        matches!(self, Self::Once { .. })
    }

    /// How often it runs when it repeats within a day, in minutes.
    pub(crate) fn every_minutes(&self) -> Option<u16> {
        match self {
            Self::Every { minutes, .. } => Some(*minutes),
            _ => None,
        }
    }

    /// The latest time it was due at or before `now`, in Unix milliseconds.
    pub(crate) fn last(&self, zone: &TimeZone, now: Timestamp) -> Option<i64> {
        let now_ms = now.as_millisecond();
        if let Self::Once { date, .. } = self {
            return self
                .slots(zone, *date)
                .into_iter()
                .find(|slot| *slot <= now_ms);
        }
        let today = now.to_zoned_datetime(zone.clone()).date();
        let mut day = today;
        for _ in 0..SEARCH_DAYS {
            if let Some(slot) = self
                .slots(zone, day)
                .into_iter()
                .rev()
                .find(|slot| *slot <= now_ms)
            {
                return Some(slot);
            }
            if self.before_start(day) {
                return None;
            }
            day = day.yesterday().ok()?;
        }
        None
    }

    /// The next time it is due after `now`, in Unix milliseconds, or `None` when it is over.
    pub(crate) fn next(&self, zone: &TimeZone, now: Timestamp) -> Option<i64> {
        let now_ms = now.as_millisecond();
        if let Self::Once { date, .. } = self {
            return self
                .slots(zone, *date)
                .into_iter()
                .find(|slot| *slot > now_ms);
        }
        let mut day = now.to_zoned_datetime(zone.clone()).date();
        for _ in 0..SEARCH_DAYS {
            if let Some(slot) = self
                .slots(zone, day)
                .into_iter()
                .find(|slot| *slot > now_ms)
            {
                return Some(slot);
            }
            if self.after_end(day) {
                return None;
            }
            day = day.tomorrow().ok()?;
        }
        None
    }

    fn before_start(&self, day: Date) -> bool {
        match self {
            Self::Once { date, .. } => day <= *date,
            Self::On { from, .. } | Self::Every { from, .. } => {
                from.is_some_and(|from| day <= from)
            }
        }
    }

    fn after_end(&self, day: Date) -> bool {
        match self {
            Self::Once { date, .. } => day >= *date,
            Self::On { until, .. } | Self::Every { until, .. } => {
                until.is_some_and(|until| day >= until)
            }
        }
    }

    fn slots(&self, zone: &TimeZone, day: Date) -> Vec<i64> {
        let at = |clock: Clock| {
            day.at(clock.hour, clock.minute, 0, 0)
                .to_zoned_datetime(zone.clone())
                .ok()
                .map(|moment| moment.timestamp().as_millisecond())
        };
        let clocks: Vec<Clock> = match self {
            Self::Once { date, at } => {
                if day == *date {
                    vec![*at]
                } else {
                    Vec::new()
                }
            }
            Self::On {
                at,
                days,
                every_weeks,
                from,
                until,
            } => {
                if within(day, *from, *until) && on(days, day) && in_week(day, *every_weeks, *from)
                {
                    at.clone()
                } else {
                    Vec::new()
                }
            }
            Self::Every {
                minutes,
                between,
                weekdays,
                from,
                until,
            } => {
                if within(day, *from, *until) && *weekdays & bit(day.weekday()) != 0 {
                    let (start, end) = between.unwrap_or((
                        Clock { hour: 0, minute: 0 },
                        Clock {
                            hour: 23,
                            minute: 59,
                        },
                    ));
                    (start.minutes()..=end.minutes())
                        .step_by(usize::from(*minutes))
                        .map(Clock::from_minutes)
                        .collect()
                } else {
                    Vec::new()
                }
            }
        };
        let mut slots: Vec<i64> = clocks.into_iter().filter_map(at).collect();
        slots.sort_unstable();
        slots.dedup();
        slots
    }

    /// When it runs, the way the owner would say it.
    pub(crate) fn said(&self) -> String {
        let strings = &words().routines;
        let mut parts: Vec<String> = Vec::new();
        match self {
            Self::Once { date, at } => parts.push((strings.once)(*date, &at.said())),
            Self::On {
                at,
                days,
                every_weeks,
                until,
                ..
            } => {
                let days = match days {
                    Days::Week(bits) => week_said(*bits),
                    Days::Month(days) => (strings.month_days)(days),
                    Days::Nth { nth, day } => (strings.month_weekday)(*nth, *day),
                };
                parts.push(if *every_weeks > 1 {
                    (strings.every_weeks)(*every_weeks, &days)
                } else {
                    days
                });
                parts.push(at.iter().map(|at| at.said()).collect::<Vec<_>>().join(", "));
                if let Some(until) = until {
                    parts.push((strings.until)(*until));
                }
            }
            Self::Every {
                minutes,
                between,
                weekdays,
                until,
                ..
            } => {
                if *weekdays != EVERY_DAY {
                    parts.push(week_said(*weekdays));
                }
                if let Some((start, end)) = between {
                    parts.push((strings.between)(&start.said(), &end.said()));
                }
                parts.push((strings.every_minutes)(*minutes));
                if let Some(until) = until {
                    parts.push((strings.until)(*until));
                }
            }
        }
        let said = parts.join(strings.separator);
        let mut chars = said.chars();
        chars.next().map_or(said.clone(), |first| {
            first.to_uppercase().chain(chars).collect()
        })
    }
}

fn ends(set: &mut impl FnMut(&str, Value), from: Option<Date>, until: Option<Date>) {
    if let Some(from) = from {
        set("from", json!(from.to_string()));
    }
    if let Some(until) = until {
        set("until", json!(until.to_string()));
    }
}

fn within(day: Date, from: Option<Date>, until: Option<Date>) -> bool {
    from.is_none_or(|from| day >= from) && until.is_none_or(|until| day <= until)
}

fn on(days: &Days, day: Date) -> bool {
    match days {
        Days::Week(bits) => *bits & bit(day.weekday()) != 0,
        Days::Month(days) => days.iter().any(|wanted| {
            day.day() == *wanted || (*wanted == -1 && day.day() == day.days_in_month())
        }),
        Days::Nth { nth, day: weekday } => {
            day.weekday() == *weekday
                && if *nth == -1 {
                    day.day() + 7 > day.days_in_month()
                } else {
                    (day.day() - 1) / 7 + 1 == *nth
                }
        }
    }
}

fn in_week(day: Date, every_weeks: u8, from: Option<Date>) -> bool {
    if every_weeks <= 1 {
        return true;
    }
    let Some(from) = from else {
        return true;
    };
    let monday = |date: Date| {
        date.checked_sub(jiff::Span::new().days(date.weekday().to_monday_zero_offset()))
            .unwrap_or(date)
    };
    let days = monday(from)
        .until(monday(day))
        .map_or(0, |span| i64::from(span.get_days()));
    (days / 7).rem_euclid(i64::from(every_weeks)) == 0
}

fn week_said(bits: u8) -> String {
    let strings = &words().routines;
    match bits {
        EVERY_DAY => String::from(strings.every_day),
        WEEKDAYS => String::from(strings.weekdays),
        WEEKEND => String::from(strings.weekend),
        bits => DAYS
            .iter()
            .filter(|(_, day)| bits & bit(*day) != 0)
            .map(|(_, day)| (strings.weekday_short)(*day))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

pub(crate) fn bit(day: Weekday) -> u8 {
    1 << day.to_monday_zero_offset()
}

fn day_name(day: Weekday) -> &'static str {
    DAYS.iter()
        .find(|(_, weekday)| *weekday == day)
        .map_or("mon", |(name, _)| name)
}

fn day_names(bits: u8) -> Value {
    Value::Array(
        DAYS.iter()
            .filter(|(_, day)| bits & bit(*day) != 0)
            .map(|(name, _)| json!(name))
            .collect(),
    )
}

fn weekday(name: &str) -> Result<Weekday, String> {
    let name = name.trim().to_lowercase();
    DAYS.iter()
        .find(|(english, _)| name.starts_with(english))
        .map(|(_, day)| *day)
        .ok_or(format!(
            "`{name}` is not a day; use mon, tue, wed, thu, fri, sat or sun"
        ))
}

fn weekdays(value: Option<&Value>) -> Result<u8, String> {
    let Some(value) = value else {
        return Ok(EVERY_DAY);
    };
    let names = value
        .as_array()
        .ok_or("`schedule.days` is a list such as [\"mon\", \"fri\"]")?;
    let mut bits = 0u8;
    for name in names {
        bits |= bit(weekday(name.as_str().unwrap_or_default())?);
    }
    if bits == 0 {
        return Err(String::from("`schedule.days` names at least one day"));
    }
    Ok(bits)
}

fn times(value: Option<&Value>) -> Result<Vec<Clock>, String> {
    let wrong = || String::from("`schedule.at` is a time as HH:MM, or a list of them");
    let texts: Vec<&str> = match value {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) => many
            .iter()
            .map(|one| one.as_str().ok_or_else(wrong))
            .collect::<Result<_, _>>()?,
        _ => return Err(wrong()),
    };
    let mut clocks: Vec<Clock> = texts
        .iter()
        .map(|text| {
            Clock::parse(text).ok_or(format!(
                "`{text}` is not a time; use HH:MM from 00:00 to 23:59"
            ))
        })
        .collect::<Result<_, _>>()?;
    clocks.sort_unstable();
    clocks.dedup();
    if clocks.is_empty() || clocks.len() > MAX_TIMES {
        return Err(format!("`schedule.at` has 1 to {MAX_TIMES} times"));
    }
    Ok(clocks)
}

fn date_field(value: &Value, key: &str) -> Result<Option<Date>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(date) => date
            .as_str()
            .and_then(|date| date.trim().parse::<Date>().ok())
            .map(Some)
            .ok_or(format!("`schedule.{key}` is a date as YYYY-MM-DD")),
    }
}

fn month_days_field(value: &Value) -> Result<Vec<i8>, String> {
    let wrong =
        || String::from("`schedule.month_days` lists days from 1 to 31, with -1 for the last day");
    let mut days: Vec<i8> = value
        .as_array()
        .ok_or_else(wrong)?
        .iter()
        .map(|day| {
            day.as_i64()
                .and_then(|day| i8::try_from(day).ok())
                .filter(|day| *day == -1 || (1..=31).contains(day))
                .ok_or_else(wrong)
        })
        .collect::<Result<_, _>>()?;
    days.sort_unstable_by_key(|day| if *day == -1 { 32 } else { *day });
    days.dedup();
    if days.is_empty() {
        return Err(wrong());
    }
    Ok(days)
}

fn nth_field(value: &Value) -> Result<Days, String> {
    let wrong = || {
        String::from(
            "`schedule.month_weekday` is {\"nth\": 1 to 5 or -1 for the last, \"day\": \"fri\"}",
        )
    };
    let nth = value
        .get("nth")
        .and_then(Value::as_i64)
        .and_then(|nth| i8::try_from(nth).ok())
        .filter(|nth| *nth == -1 || (1..=5).contains(nth))
        .ok_or_else(wrong)?;
    let day = weekday(value.get("day").and_then(Value::as_str).ok_or_else(wrong)?)?;
    Ok(Days::Nth { nth, day })
}

#[cfg(test)]
#[path = "schedule.test.rs"]
mod tests;
