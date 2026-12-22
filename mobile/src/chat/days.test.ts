import { expect, test } from "bun:test";
import type { Line } from "../link/link";
import { wordsFor } from "../words";
import { dayName, daysOf } from "./days";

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
