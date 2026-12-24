import { expect, test } from "bun:test";
import { marked } from "./marked";

test("a text is cut where its marks are", () => {
  expect(
    marked("🌱 화분에 물 주기", [
      { from: 3, to: 5 },
      { from: 7, to: 8 },
    ]).map((part) => [part.text, part.marked]),
  ).toEqual([
    ["🌱 ", false],
    ["화분", true],
    ["에 ", false],
    ["물", true],
    [" 주기", false],
  ]);
});

test("marks out of order or past the end leave the text whole", () => {
  const parts = marked("치과", [
    { from: 1, to: 9 },
    { from: 0, to: 1 },
  ]);
  expect(parts.map((part) => part.text).join("")).toBe("치과");
  expect(marked("치과", []).map((part) => part.marked)).toEqual([false]);
});
