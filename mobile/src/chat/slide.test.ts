import { expect, test } from "bun:test";
import { landsOpen, slidTo } from "./slide";

const WIDE = 300;

test("the panel follows the finger from where it was, and stops at its ends", () => {
  expect(slidTo(false, 0, WIDE)).toBe(0);
  expect(slidTo(false, 150, WIDE)).toBe(0.5);
  expect(slidTo(false, 900, WIDE)).toBe(1);
  expect(slidTo(false, -40, WIDE)).toBe(0);
  expect(slidTo(true, -150, WIDE)).toBe(0.5);
  expect(slidTo(true, 40, WIDE)).toBe(1);
  expect(slidTo(true, -900, WIDE)).toBe(0);
  expect(slidTo(true, -10, 0)).toBe(1);
});

test("a slow drag lands on the side it passed far enough toward", () => {
  expect(landsOpen(false, 60, 0, WIDE)).toBe(false);
  expect(landsOpen(false, 130, 0, WIDE)).toBe(true);
  expect(landsOpen(true, -60, 0, WIDE)).toBe(true);
  expect(landsOpen(true, -130, 0, WIDE)).toBe(false);
});

test("a flick lands where it was thrown, however short", () => {
  expect(landsOpen(false, 30, 800, WIDE)).toBe(true);
  expect(landsOpen(true, -30, -800, WIDE)).toBe(false);
  expect(landsOpen(false, 200, -800, WIDE)).toBe(false);
  expect(landsOpen(true, -200, 800, WIDE)).toBe(true);
});
