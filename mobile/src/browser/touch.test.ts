import { expect, test } from "bun:test";
import { onPage, pageMoved, shownIn } from "./touch";

const WIDE = { uri: "data:,", width: 1280, height: 800 };

test("a wider page sits in the middle of the area at its own shape", () => {
  expect(shownIn({ width: 640, height: 800 }, WIDE)).toEqual({
    left: 0,
    top: 200,
    width: 640,
    height: 400,
  });
});

test("a touch lands on the page point under it, and off the page it lands nowhere", () => {
  const area = { width: 640, height: 800 };
  expect(onPage({ x: 320, y: 400 }, area, WIDE)).toEqual({ x: 640, y: 400 });
  expect(onPage({ x: 320, y: 100 }, area, WIDE)).toBeNull();
});

test("a drag moves the page by as many page pixels as it covers", () => {
  expect(
    pageMoved({ x: 10, y: -5 }, { width: 640, height: 800 }, WIDE),
  ).toEqual({ x: 20, y: -10 });
});
