import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { wordsFor } from "./words";

const OFFHAND = readFileSync(
  join(import.meta.dir, "../../guards/offhand-words.txt"),
  "utf8",
)
  .trim()
  .split("\n")
  .map((line) => line.trim().split(" = ")[0] ?? line);

function strings(value: unknown): readonly string[] {
  if (typeof value === "string") {
    return [value];
  }
  return typeof value === "object" && value !== null
    ? Object.values(value).flatMap(strings)
    : [];
}

test("no string says offhand what has a settled word", () => {
  const said = [...strings(wordsFor("ko")), ...strings(wordsFor("en"))];
  expect(said.length).toBeGreaterThan(100);
  expect(OFFHAND.length).toBeGreaterThan(20);
  expect(
    said.filter((text) =>
      OFFHAND.some((word) => text.toLowerCase().includes(word)),
    ),
  ).toEqual([]);
});

test("no Korean string is formal or a bare order", () => {
  const ordering = strings(wordsFor("ko")).filter((text) =>
    /니다|(?<!하|보|주)세요/u.test(text.replaceAll("하세요,", "")),
  );
  expect(ordering).toEqual([]);
});
