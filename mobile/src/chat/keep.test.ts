import { expect, test } from "bun:test";
import { keptTogether } from "./keep";

test("a Korean word holds together and still breaks at its spaces", () => {
  expect(keptTogether("치과 예약")).toBe("치\u2060과 예\u2060약");
});

test("words that are not Korean are left as written", () => {
  expect(keptTogether("share me, 7:00")).toBe("share me, 7:00");
  expect(keptTogether("우유,달걀")).toBe("우\u2060유,달\u2060걀");
});

test("a number holds to the Korean counter after it", () => {
  expect(keptTogether("3억 4,017만 토큰")).toBe(
    "3\u2060억 4,017\u2060만 토\u2060큰",
  );
  expect(keptTogether("12월 13일")).toBe("12\u2060월 13\u2060일");
});
