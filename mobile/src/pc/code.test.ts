import { expect, test } from "bun:test";
import { invited } from "./code";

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
