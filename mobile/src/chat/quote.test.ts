import { expect, test } from "bun:test";
import type { Line } from "../link/link";
import { QUOTE_KEPT, quotable, quoteOf, quotedLine } from "./quote";

function line(id: string, text: string, at: number): Line {
  return {
    id,
    speaker: "assistant",
    origin: null,
    text,
    files: [],
    blocks: [],
    at,
    quote: null,
  };
}

test("a quote keeps the first words of a long line, as the PC does", () => {
  const long = `${"가".repeat(QUOTE_KEPT - 1)} ${"나".repeat(10)}`;
  expect(quoteOf(line("1", `  ${long}  `, 3))).toEqual({
    by: "assistant",
    text: `${"가".repeat(QUOTE_KEPT - 1)}…`,
    at: 3,
  });
  expect(quoteOf(line("1", " short ", 3)).text).toBe("short");
  expect(quoteOf(line("1", "\u0085a\u00a0b\u0085", 3)).text).toBe("a\u00a0b");
  expect(quoteOf(line("1", "\ufeffa\ufeff", 3)).text).toBe("\ufeffa\ufeff");
});

test("a quote finds the last line it was made from", () => {
  const lines = [line("1", "same", 5), line("2", "same", 5), line("3", "x", 6)];
  expect(quotedLine(lines, quoteOf(lines[0] ?? line("", "", 0)))?.id).toBe("2");
  expect(
    quotedLine(lines, { by: "owner", text: "same", at: 5 }),
  ).toBeUndefined();
});

test("files sent alone are quoted by their names, as the PC does", () => {
  const files = [
    { id: "1", name: "report.pdf" },
    { id: "2", name: "photo.png" },
  ];
  expect(quoteOf({ ...line("1", "", 1), files }).text).toBe(
    "report.pdf, photo.png",
  );
});

test("a routine's words are answered here, and another app's in that app", () => {
  const said = line("1", "hi", 1);
  const from = (channel: string) => ({
    ...said,
    origin: { channel, place: "C1", alsoTo: null },
  });
  expect(quotable(said)).toBe(true);
  expect(quotable(from("routine"))).toBe(true);
  expect(quotable(from("slack"))).toBe(false);
  expect(quotable(line("1", " ", 1))).toBe(false);
});

test("a channel's words shown here are not answered here", () => {
  const here = {
    id: "1",
    speaker: "assistant",
    origin: null,
    text: "checked it",
    files: [],
    blocks: [],
    at: 1,
    quote: null,
  } as const;
  expect(quotable(here)).toBe(true);
  expect(quotable({ ...here, from: { topic: "work", name: "업무" } })).toBe(
    false,
  );
});
