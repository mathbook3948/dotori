import { expect, test } from "bun:test";
import type { Line } from "../link/link";
import { QUOTE_KEPT, quoteOf, quotedLine } from "./quote";

function line(id: string, text: string, at: number): Line {
  return {
    id,
    speaker: "assistant",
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
