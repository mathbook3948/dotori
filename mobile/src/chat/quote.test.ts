import { expect, test } from "bun:test";
import type { Line } from "../link/link";
import {
  openingOf,
  QUOTE_KEPT,
  QUOTE_SHOWN,
  quotable,
  quoteOf,
  quotedLine,
} from "./quote";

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

test("a very long line is cut where the PC cuts it", () => {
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

test("a long line is quoted whole, shown by its first words, and found by an old short quote", () => {
  const long = `${"가".repeat(QUOTE_SHOWN - 1)} ${"나".repeat(50)}`;
  const said = line("1", long, 5);
  const whole = quoteOf(said);
  expect(whole.text).toBe(long);
  const cut = `${"가".repeat(QUOTE_SHOWN - 1)}…`;
  expect(openingOf(whole)).toBe("가".repeat(QUOTE_SHOWN - 1));
  expect(quotedLine([said], { ...whole, text: cut })?.id).toBe("1");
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

test("anything said is answered, wherever it was said", () => {
  const said = line("1", "hi", 1);
  const from = (channel: string) => ({
    ...said,
    origin: { channel, place: "C1", alsoTo: null },
  });
  expect(quoteOf(said)).toEqual({ by: "assistant", text: "hi", at: 1 });
  for (const channel of ["routine", "slack", "discord"]) {
    expect(quotable(from(channel))).toBe(true);
    expect(quoteOf(from(channel)).saidIn).toEqual({ channel, place: "C1" });
  }
  expect(quoteOf({ ...from("slack"), speaker: "owner" }).by).toBe("owner");
  expect(quotable(line("1", " ", 1))).toBe(false);
});

test("what another topic passed here is quoted as the assistant's", () => {
  const passed: Line = {
    ...line("1", "ship it", 1),
    speaker: "owner",
    origin: { channel: "topic", place: "req:work:default:1", alsoTo: null },
  };
  expect(quoteOf(passed).by).toBe("assistant");
});

test("a topic's words shown here are quoted with that topic", () => {
  const here: Line = {
    ...line("1", "checked it", 1),
    from: { topic: "work", name: "업무" },
  };
  expect(quotable(here)).toBe(true);
  expect(quoteOf(here).saidIn).toEqual({
    channel: "topic",
    place: "reply:work",
  });
});
