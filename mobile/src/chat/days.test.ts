import { expect, test } from "bun:test";
import type { Line } from "../link/link";
import { wordsFor } from "../words";
import { dayName, daysOf, limitSaid } from "./days";

const ko = wordsFor("ko");
const en = wordsFor("en");
const NOW = new Date(2026, 11, 19, 15, 0);

function said(id: string, at: Date): Line {
  return {
    id,
    speaker: "owner",
    origin: null,
    text: id,
    files: [],
    blocks: [],
    at: at.getTime(),
    quote: null,
  };
}

test("a day reads as today, yesterday, or its date as the PC window writes it", () => {
  expect(dayName(new Date(2026, 11, 19, 0, 1), NOW, ko)).toBe(ko.today);
  expect(dayName(new Date(2026, 11, 18, 23, 59), NOW, ko)).toBe(ko.yesterday);
  expect(dayName(new Date(2026, 11, 16), NOW, ko)).toBe("12월 16일 수요일");
  expect(dayName(new Date(2025, 0, 2), NOW, ko)).toBe("2025년 1월 2일 목요일");
  expect(dayName(new Date(2026, 11, 16), NOW, en)).toBe(
    "Wednesday, December 16",
  );
  expect(dayName(new Date(2025, 0, 2), NOW, en)).toBe(
    "Thursday, January 2, 2025",
  );
});

test("only the first line of each day carries the day", () => {
  const lines = [
    said("a", new Date(2026, 11, 18, 9)),
    said("b", new Date(2026, 11, 18, 21)),
    said("c", new Date(2026, 11, 19, 8)),
    { ...said("d", NOW), at: 0 },
    said("e", new Date(2026, 11, 19, 9)),
  ];
  expect([...daysOf(lines, NOW, ko)]).toEqual([
    ["a", ko.yesterday],
    ["c", ko.today],
  ]);
});

test("a usage limit says when it lifts by the day and the clock, until it did", () => {
  const now = NOW.getTime();
  const said = (at: Date | null, words = ko) =>
    limitSaid(at === null ? null : at.getTime(), now, words);
  expect(said(null)).toBe(ko.jobLimited);
  expect(said(NOW)).toBe(ko.jobLimited);
  expect(said(new Date(2026, 11, 19, 17, 5))).toBe(
    "사용 한도에 걸렸어요. 오후 5:05에 풀려요.",
  );
  expect(said(new Date(2026, 11, 20, 0, 30))).toBe(
    "사용 한도에 걸렸어요. 내일 오전 12:30에 풀려요.",
  );
  expect(said(new Date(2027, 0, 2, 12, 0))).toBe(
    "사용 한도에 걸렸어요. 1월 2일 오후 12:00에 풀려요.",
  );
  expect(said(new Date(2027, 0, 2, 9, 0), en)).toBe(
    "Hit the usage limit. It resets on January 2 at 9:00 AM.",
  );
});
