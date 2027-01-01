import { expect, test } from "bun:test";
import { laidOut } from "./laidOut";

const OPTIONS = [
  { id: "a", label: "aaa" },
  { id: "b", label: "b" },
];

function places(letter: number): readonly (readonly [number, number])[] {
  return laidOut(OPTIONS, (label) => label.length * letter).map(
    ({ left, width }) => [left, width],
  );
}

test("choices are all alike while the longest label fits", () => {
  expect(places(32)).toEqual([
    [0, 136],
    [136, 136],
  ]);
});

test("a longer label gives every choice the width its own label needs", () => {
  expect(places(33)).toEqual([
    [0, 139],
    [139, 73],
  ]);
});
