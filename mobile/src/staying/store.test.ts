import { expect, test } from "bun:test";
import { rowAt, stayPut } from "./store";

test("the row at a height is the one that covers it", () => {
  const rows = [0, 40, 100, 130].map((offsetTop, at, all) => ({
    offsetTop,
    offsetHeight: (all[at + 1] ?? 200) - offsetTop,
    isConnected: true,
  }));
  expect(rowAt(rows, 0)).toBe(rows[0]);
  expect(rowAt(rows, 39)).toBe(rows[0]);
  expect(rowAt(rows, 40)).toBe(rows[1]);
  expect(rowAt(rows, 199)).toBe(rows[3]);
  expect(rowAt(rows, 200)).toBeUndefined();
  expect(rowAt([], 0)).toBeUndefined();
});

test("a native list, which has the name of a listener but no listener, is left alone", () => {
  const list = {
    scrollTop: 0,
    firstElementChild: { children: [] },
    addEventListener: undefined,
  };
  expect(() => stayPut({ getScrollableNode: () => list })).not.toThrow();
});
