import { expect, test } from "bun:test";
import { firstRows, partsOf } from "./long";

function lines(count: number): string {
  return Array.from({ length: count }, (_, at) => `line ${at + 1}`).join("\n");
}

test("a text of a few rows shows whole", () => {
  expect(firstRows("")).toBeNull();
  expect(firstRows("done\n")).toBeNull();
  expect(firstRows(`${lines(12)}\n\n`)).toBeNull();
});

test("a long text shows its first rows", () => {
  expect(firstRows(lines(13))).toBe(lines(8));
  expect(firstRows(lines(90_000))).toBe(lines(8));
});

test("one long line folds by the rows it wraps to", () => {
  expect(firstRows("a".repeat(480))).toBeNull();
  expect(firstRows("a".repeat(481))).toBe("a".repeat(320));
  expect(firstRows("가".repeat(241))).toBe("가".repeat(160));
});

test("a wrapped row ends between words", () => {
  const shown = firstRows("word ".repeat(200));
  expect(shown).toMatch(/^(word )+word$/u);
});

test("the parts of a long text hold all of it, a few rows each", () => {
  const told = partsOf(lines(100));
  expect(told.map((part) => part.text.split("\n").length)).toEqual([
    40, 40, 20,
  ]);
  expect(told.map((part) => part.text).join("\n")).toBe(lines(100));

  const line = "🐿️ acorn ".repeat(2000).trimEnd();
  const pieces = partsOf(line);
  expect(pieces.length).toBeGreaterThan(5);
  expect(pieces.map((part) => part.text).join("")).toBe(line);
});

test("a text that ends where a part does has no empty part after it", () => {
  expect(partsOf(lines(40)).map((part) => part.text)).toEqual([lines(40)]);
});
