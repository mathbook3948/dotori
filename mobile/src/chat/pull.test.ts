import { expect, test } from "bun:test";
import { isPast, pulledTo, reachOf } from "./pull";

const REACH = 64;

test("a pull to the right does not move the row", () => {
  expect(pulledTo(40, REACH)).toBe(0);
  expect(pulledTo(0, REACH)).toBe(0);
});

test("up to the reach the row follows the finger", () => {
  expect(pulledTo(-30, REACH)).toBe(-30);
  expect(pulledTo(-REACH, REACH)).toBe(-REACH);
});

test("past the reach the row moves less than the finger, and never twice the reach", () => {
  const near = pulledTo(-REACH - 20, REACH);
  const far = pulledTo(-REACH - 200, REACH);
  const farther = pulledTo(-REACH - 2000, REACH);
  expect(near).toBeLessThan(-REACH);
  expect(near).toBeGreaterThan(-REACH - 20);
  expect(far).toBeLessThan(near);
  expect(farther).toBeLessThan(far);
  expect(farther).toBeGreaterThan(-2 * REACH);
});

test("the row slows down smoothly at the reach", () => {
  const before = pulledTo(-REACH + 1, REACH) - pulledTo(-REACH, REACH);
  const after = pulledTo(-REACH, REACH) - pulledTo(-REACH - 1, REACH);
  expect(after).toBeGreaterThan(0.5 * before);
  expect(after).toBeLessThan(before);
});

test("the row answers once it reaches the mark", () => {
  expect(isPast(pulledTo(-REACH + 1, REACH), REACH)).toBe(false);
  expect(isPast(pulledTo(-REACH, REACH), REACH)).toBe(true);
  expect(isPast(pulledTo(-REACH - 300, REACH), REACH)).toBe(true);
});

test("a reply needs a short pull, a removal half the row", () => {
  expect(reachOf("owner", 393)).toBe(64);
  expect(reachOf("assistant", 393)).toBe(64);
  expect(reachOf("routine", 393)).toBe(196.5);
  expect(reachOf("routine", 0)).toBe(64);
});
