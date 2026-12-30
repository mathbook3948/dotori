import type { Line } from "../link/link";
import { filled, words as kept } from "../words";

type DayWords = {
  readonly today: string;
  readonly yesterday: string;
  readonly weekdays: string;
  readonly months: string;
  readonly dayThisYear: string;
  readonly dayOtherYear: string;
};

type ClockWords = {
  readonly clockMorning: string;
  readonly clockAfternoon: string;
};

type LimitWords = ClockWords & {
  readonly months: string;
  readonly shortDay: string;
  readonly jobLimited: string;
  readonly jobLimitedToday: string;
  readonly jobLimitedTomorrow: string;
  readonly jobLimitedOn: string;
};

const DAY_MS = 24 * 60 * 60 * 1000;

function dayKey(at: Date): number {
  return Date.UTC(at.getFullYear(), at.getMonth(), at.getDate());
}

export function dayName(at: Date, now: Date, words: DayWords = kept): string {
  const gap = (dayKey(now) - dayKey(at)) / DAY_MS;
  if (gap === 0) {
    return words.today;
  }
  if (gap === 1) {
    return words.yesterday;
  }
  const parts = {
    year: String(at.getFullYear()),
    month: words.months.split(" ")[at.getMonth()] ?? "",
    day: String(at.getDate()),
    weekday: words.weekdays.split(" ")[at.getDay()] ?? "",
  };
  return filled(
    at.getFullYear() === now.getFullYear()
      ? words.dayThisYear
      : words.dayOtherYear,
    parts,
  );
}

export function clockName(at: Date, words: ClockWords = kept): string {
  const hour = at.getHours();
  const minute = String(at.getMinutes()).padStart(2, "0");
  return filled(hour < 12 ? words.clockMorning : words.clockAfternoon, {
    time: `${String(hour % 12 === 0 ? 12 : hour % 12)}:${minute}`,
  });
}

export function limitSaid(
  resets: number | null,
  now: number,
  words: LimitWords = kept,
): string {
  if (resets === null || resets <= now) {
    return words.jobLimited;
  }
  const at = new Date(resets);
  const gap = (dayKey(at) - dayKey(new Date(now))) / DAY_MS;
  const pattern =
    gap === 0
      ? words.jobLimitedToday
      : gap === 1
        ? words.jobLimitedTomorrow
        : words.jobLimitedOn;
  return filled(pattern, {
    day: filled(words.shortDay, {
      month: words.months.split(" ")[at.getMonth()] ?? "",
      day: String(at.getDate()),
    }),
    clock: clockName(at, words),
  });
}

export function daysOf(
  lines: readonly Line[],
  now: Date,
  words: DayWords = kept,
): ReadonlyMap<string, string> {
  const days = new Map<string, string>();
  let last: number | null = null;
  for (const line of lines) {
    if (line.at <= 0) {
      continue;
    }
    const at = new Date(line.at);
    const key = dayKey(at);
    if (key !== last) {
      days.set(line.id, dayName(at, now, words));
      last = key;
    }
  }
  return days;
}
