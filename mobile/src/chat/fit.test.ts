import { expect, test } from "bun:test";
import { fitOf } from "./fit";

test("one drawn line needs no fit", () => {
  expect(
    fitOf("k", [
      { left: 0, top: 0, width: 80 },
      { left: 80, top: 0, width: 40 },
    ]),
  ).toBeNull();
});

test("wrapped lines fit to the widest, rounded up", () => {
  expect(
    fitOf("k", [
      { left: 10, top: 0, width: 150.2 },
      { left: 10, top: 22, width: 90 },
    ]),
  ).toEqual({ key: "k", widest: 151 });
});

test("parts of one line add up, from the leftmost to the rightmost", () => {
  expect(
    fitOf("k", [
      { left: 0, top: 0.4, width: 60 },
      { left: 60, top: 0, width: 70 },
      { left: 0, top: 21.6, width: 100 },
    ]),
  ).toEqual({ key: "k", widest: 130 });
});
