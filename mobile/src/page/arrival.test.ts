import { expect, test } from "bun:test";
import { arrival } from "./arrival";

test("a page waits while the PC is on its way and says so once it is cut off", () => {
  expect(arrival(null, "starting")).toEqual({ kind: "waiting" });
  expect(arrival(null, "connecting")).toEqual({ kind: "waiting" });
  expect(arrival(null, "open")).toEqual({ kind: "waiting" });
  expect(arrival(null, "lost")).toEqual({ kind: "away" });
  expect(arrival(null, "stuck")).toEqual({ kind: "away" });
});

test("a page keeps what it heard last when the PC goes away", () => {
  expect(arrival(1, "open")).toEqual({ kind: "here", value: 1, away: false });
  expect(arrival(1, "lost")).toEqual({ kind: "here", value: 1, away: true });
});
