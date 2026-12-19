import type { Line } from "../link/link";
import { words as kept } from "../words";

type DayWords = {
  readonly today: string;
  readonly yesterday: string;
  readonly weekdays: string;
  readonly months: string;
  readonly dayThisYear: string;
  readonly dayOtherYear: string;
};

const DAY_MS = 24 * 60 * 60 * 1000;

function dayKey(at: Date): number {
  return Date.UTC(at.getFullYear(), at.getMonth(), at.getDate());
}

function filled(pattern: string, parts: Readonly<Record<string, string>>) {
  return pattern.replace(/\{(\w+)\}/g, (whole, name: string) => {
    return parts[name] ?? whole;
  });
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
