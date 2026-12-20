import { expect, test } from "bun:test";
import { keptTogether } from "./keep";

test("a Korean word holds together and still breaks at its spaces", () => {
  expect(keptTogether("치과 예약")).toBe("치\u2060과 예\u2060약");
});

test("words that are not Korean are left as written", () => {
  expect(keptTogether("share me, 7:00")).toBe("share me, 7:00");
  expect(keptTogether("우유,달걀")).toBe("우\u2060유,달\u2060걀");
});
