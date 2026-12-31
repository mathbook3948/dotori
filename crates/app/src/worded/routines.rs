//! The routines page in words: each routine's schedule, its next run and what it is waiting on.

use dotori_link::window::Hinted;
use dotori_link::window::RoutineList;
use dotori_link::window::RoutineRow;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::routines::Deliver;
use crate::routines::Routine;
use crate::routines::Routines;
use crate::when::near_day;
use crate::words::words;

pub(crate) fn under(routine: &Routine) -> String {
    let schedule = routine.meta.schedule.said();
    match sent(routine) {
        Some(sent) => format!("{schedule}, {sent}"),
        None => schedule,
    }
}

pub(crate) fn sent(routine: &Routine) -> Option<String> {
    let to = routine.meta.deliver_to;
    (to != Deliver::Chat).then(|| (words().routines.sent_to)(brand(to)))
}

pub(crate) fn shown_next(routine: &Routine, zone: &TimeZone, now: Timestamp) -> Option<String> {
    next_run(routine, zone, now).filter(|_| routine.meta.enabled && !routine.meta.schedule.once())
}

pub(crate) fn failed(routine: &Routine) -> Option<&'static str> {
    routine
        .run
        .error
        .as_ref()
        .filter(|_| routine.checks)
        .map(|_| words().routines.failed)
}

/// The routines page worded for a window on another device, with why the owner's last change
/// did not take, if it did not.
pub(crate) fn listed(routines: &Routines, failed_change: Option<String>) -> RoutineList {
    let strings = &words().routines;
    let shown = routines.list().unwrap_or_default();
    let zone = routines.zone();
    let now = Timestamp::now();
    RoutineList {
        about: (strings.caption)(),
        routines: shown
            .routines
            .iter()
            .map(|routine| RoutineRow {
                id: routine.stem.clone(),
                name: routine.meta.name.clone(),
                about: routine.meta.description.clone(),
                under: under(routine),
                next: shown_next(routine, &zone, now),
                on: routine.meta.enabled,
                failed: failed(routine).map(String::from),
                app: (routine.meta.deliver_to != Deliver::Chat)
                    .then(|| String::from(routine.meta.deliver_to.name())),
            })
            .collect(),
        broken: shown
            .broken
            .iter()
            .map(|broken| Hinted {
                title: (strings.broken)(&broken.stem),
                hint: String::from(strings.broken_hint),
            })
            .collect(),
        empty: Hinted {
            title: String::from(strings.empty),
            hint: String::from(strings.empty_hint),
        },
        failed: failed_change,
    }
}

fn next_run(routine: &Routine, zone: &TimeZone, now: Timestamp) -> Option<String> {
    let at = next_at(routine, zone, now)?;
    Some(coming_at(at, now.to_zoned_datetime(zone.clone()).date()))
}

/// A coming run as the owner reads it: its day from `today`, then its time.
pub(crate) fn coming_at(at: DateTime, today: Date) -> String {
    format!(
        "{} {}",
        near_day(at.date(), today),
        (words().routines.clock)(at.hour(), at.minute())
    )
}

/// When `routine` runs next, read in `zone`.
pub(crate) fn next_at(routine: &Routine, zone: &TimeZone, now: Timestamp) -> Option<DateTime> {
    let next = routine.next(zone, now)?;
    Some(
        Timestamp::from_millisecond(next)
            .ok()?
            .to_zoned_datetime(zone.clone())
            .datetime(),
    )
}

/// The name a connection goes by, as its own mark spells it.
pub(crate) fn brand(deliver: Deliver) -> &'static str {
    match deliver {
        Deliver::Chat => words().chat.routine_channel,
        Deliver::Telegram => "Telegram",
        Deliver::Discord => "Discord",
        Deliver::Slack => "Slack",
    }
}
