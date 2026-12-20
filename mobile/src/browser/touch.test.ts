import { expect, test } from "bun:test";
import {
  DEEPEST,
  WHOLE,
  nudged,
  onPage,
  pageMoved,
  panned,
  pointed,
  shownIn,
  unzoomed,
  zoomed,
} from "./touch";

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

test("pinching grows the view around the fingers and never past the page's edges", () => {
  const area = { width: 400, height: 800 };
  const twice = zoomed(WHOLE, { x: 200, y: 400 }, 2, area);
  expect(twice).toEqual({ zoom: 2, x: -200, y: -400 });
  expect(unzoomed({ x: 200, y: 400 }, twice)).toEqual({ x: 200, y: 400 });
  expect(zoomed(twice, { x: 0, y: 0 }, 0.1, area)).toEqual(WHOLE);
  expect(zoomed(WHOLE, { x: 0, y: 0 }, 100, area).zoom).toBe(DEEPEST);
  expect(panned(twice, { x: 500, y: 0 }, area)).toEqual({
    zoom: 2,
    x: 0,
    y: -400,
  });
});

test("the pointer moves by page pixels and stays on the page", () => {
  const pointer = nudged({ x: 10, y: 10 }, { x: -30, y: 5 }, WIDE);
  expect(pointer).toEqual({ x: 0, y: 15 });
  expect(
    pointed({ x: 640, y: 400 }, { width: 640, height: 800 }, WIDE),
  ).toEqual({ x: 320, y: 400 });
});
