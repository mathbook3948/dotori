import { expect, test } from "bun:test";
import { wordsFor } from "./words";

const OFFHAND = [
  "채팅창",
  "허락",
  "지우",
  "지울",
  "고르",
  "골라",
  "찾기",
  "빼기",
  "알아서",
  "묻지 않",
  "맡겨 주",
  "닿지",
  "다시 해 ",
  "erase",
  "Erase",
  "without asking",
];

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
  expect(
    said.filter((text) => OFFHAND.some((word) => text.includes(word))),
  ).toEqual([]);
});

test("no Korean string is formal or a bare order", () => {
  const ordering = strings(wordsFor("ko")).filter((text) =>
    /니다|(?<!하|보|주)세요/u.test(text.replaceAll("하세요,", "")),
  );
  expect(ordering).toEqual([]);
});
