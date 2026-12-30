//! When each line of the conversation was said, as the owner reads it: a line between days, and
//! the time of each line, which shows while the pointer rests on it.

use dotori_link::window::ToWindow;
use jiff::Span;
use jiff::Timestamp;
use jiff::ZonedDateTime;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::words::words;

/// What to show around one line of the conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mark {
    /// The day, shown above the line when it is the first of that day.
    pub(crate) day: Option<String>,
    /// The time the line was said, when it is known.
    pub(crate) time: Option<String>,
}

/// The marks for every line, in order, read in `zone` on the day `today`.
pub(crate) fn marks(lines: &[ToWindow], zone: &TimeZone, today: Date) -> Vec<Mark> {
    let mut last_day = None;
    lines
        .iter()
        .map(|line| {
            let Some(at) = said_at(line) else {
                return Mark::default();
            };
            let Some(at) = local(at, zone) else {
                return Mark::default();
            };
            let date = at.date();
            let day = (last_day != Some(date)).then(|| day_name(date, today));
            last_day = Some(date);
            Mark {
                day,
                time: Some(clock(&at)),
            }
        })
        .collect()
}

/// When the line was said, in milliseconds since the Unix epoch, for a line the conversation shows.
pub(crate) fn said_at(line: &ToWindow) -> Option<i64> {
    match line.itself() {
        ToWindow::Owner { at, .. }
        | ToWindow::Reply { at, .. }
        | ToWindow::Traffic { at, .. }
        | ToWindow::Ask { at, .. }
        | ToWindow::Job { at, .. }
        | ToWindow::Form { at, .. }
        | ToWindow::ModelFailed { at, .. } => Some(*at),
        ToWindow::From { .. }
        | ToWindow::BrowserAt { .. }
        | ToWindow::Named { .. }
        | ToWindow::Live { .. }
        | ToWindow::Working { .. }
        | ToWindow::JobNow { .. }
        | ToWindow::SoughtFile { .. }
        | ToWindow::FilePiece { .. }
        | ToWindow::JobStopFailed { .. }
        | ToWindow::Decided { .. }
        | ToWindow::Lapsed { .. }
        | ToWindow::Ran { .. }
        | ToWindow::FormClosed { .. }
        | ToWindow::Retried
        | ToWindow::Again
        | ToWindow::Reveal { .. }
        | ToWindow::Screen { .. }
        | ToWindow::ScreenDown
        | ToWindow::Notice { .. }
        | ToWindow::NoticeGone { .. }
        | ToWindow::NoticesGone
        | ToWindow::Glanced { .. }
        | ToWindow::Found { .. }
        | ToWindow::PastShown { .. }
        | ToWindow::RoutinesListed { .. }
        | ToWindow::SkillsListed { .. }
        | ToWindow::SiteIcons { .. }
        | ToWindow::SkillShown { .. }
        | ToWindow::MemoryListed { .. }
        | ToWindow::FactShown { .. }
        | ToWindow::UsageShown { .. }
        | ToWindow::Kept { .. }
        | ToWindow::Taken { .. }
        | ToWindow::SettingsShown { .. }
        | ToWindow::VaultListed { .. }
        | ToWindow::ConnectorsListed { .. }
        | ToWindow::Unanswered { .. }
        | ToWindow::Persona { .. }
        | ToWindow::Pcs { .. }
        | ToWindow::Topics { .. }
        | ToWindow::Topic { .. }
        | ToWindow::Quitting => None,
    }
}

/// Today where this PC is.
pub(crate) fn today(zone: &TimeZone) -> Date {
    Timestamp::now().to_zoned_datetime(zone.clone()).date()
}

fn local(at: i64, zone: &TimeZone) -> Option<ZonedDateTime> {
    if at <= 0 {
        return None;
    }
    Some(
        Timestamp::from_millisecond(at)
            .ok()?
            .to_zoned_datetime(zone.clone()),
    )
}

fn clock(at: &ZonedDateTime) -> String {
    (words().routines.clock)(at.hour(), at.minute())
}

/// The day as the owner reads it: today, yesterday, or its date.
pub(crate) fn day_name(date: Date, today: Date) -> String {
    let strings = &words().routines;
    if date == today {
        return String::from(strings.today);
    }
    if today.yesterday().ok() == Some(date) {
        return String::from(strings.yesterday);
    }
    if date.year() == today.year() {
        (strings.day_this_year)(date)
    } else {
        (strings.day_other_year)(date)
    }
}

/// A day near `today` in a few words: today, tomorrow or yesterday, a short date within a year
/// either way, or the whole date past that.
pub(crate) fn near_day(day: Date, today: Date) -> String {
    let strings = &words().routines;
    let year = Span::new().years(1);
    if day == today {
        String::from(strings.today)
    } else if today.tomorrow().ok() == Some(day) {
        String::from(strings.tomorrow)
    } else if today.yesterday().ok() == Some(day) {
        String::from(strings.yesterday)
    } else if today.saturating_sub(year) < day && day < today.saturating_add(year) {
        (strings.short_day)(day)
    } else {
        format!("{}.{:02}.{:02}", day.year(), day.month(), day.day())
    }
}

/// The day of `at`, in milliseconds since the Unix epoch, named as [`near_day`] does.
pub(crate) fn day_of(at: i64, zone: &TimeZone, today: Date) -> String {
    local(at, zone)
        .map(|at| near_day(at.date(), today))
        .unwrap_or_default()
}

/// The day of `at`, as [`day_of`], and the time.
pub(crate) fn moment(at: i64, zone: &TimeZone, today: Date) -> String {
    local(at, zone)
        .map(|at| format!("{} {}", near_day(at.date(), today), clock(&at)))
        .unwrap_or_default()
}

/// The day of a time still to come, for a sentence that says when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ahead {
    Today,
    Tomorrow,
    /// Any later day, named as [`near_day`] does.
    On(String),
}

/// The day and the time of `at`, seen from `now`, both in milliseconds since the Unix epoch.
pub(crate) fn ahead(at: i64, now: i64, zone: &TimeZone) -> Option<(Ahead, String)> {
    let at = local(at, zone)?;
    let today = local(now, zone)?.date();
    let day = at.date();
    let ahead = if day == today {
        Ahead::Today
    } else if today.tomorrow().ok() == Some(day) {
        Ahead::Tomorrow
    } else {
        Ahead::On(near_day(day, today))
    };
    Some((ahead, clock(&at)))
}

#[cfg(test)]
#[path = "when.test.rs"]
mod tests;
