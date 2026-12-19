import { expect, test } from "bun:test";
import { CONNECT, HOME, invited, screenFor } from "./code";

const CODE = "dotori://192.168.0.2:7000,10.0.0.3:7000#ab12cd34";

test("an invite code opened as a link is read as the code", () => {
  expect(invited(CODE)).toBe(CODE);
  expect(invited(` ${CODE}\n`)).toBe(CODE);
});

test("any other link is not a code", () => {
  expect(invited("/connect")).toBeNull();
  expect(invited("dotori://chat")).toBeNull();
  expect(invited("dotori://a b#c")).toBeNull();
});

test("a code opens where the connect screen already is, or above the chat", () => {
  expect(screenFor("unpaired")).toBe(HOME);
  expect(screenFor("stuck")).toBe(HOME);
  expect(screenFor("open")).toBe(CONNECT);
  expect(screenFor("lost")).toBe(CONNECT);
});
