import { expect, test } from "bun:test";
import { codeKeptTogether, keptTogether } from "./keep";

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

test("code holds together and breaks only at its spaces or after a path separator", () => {
  expect(codeKeptTogether("C:\\Users\\<레포>")).toBe(
    "C\u2060:\u2060\\\u200BU\u2060s\u2060e\u2060r\u2060s\u2060\\\u200B<\u2060레\u2060포\u2060>",
  );
  expect(codeKeptTogether(".claude/skills")).toBe(
    ".\u2060c\u2060l\u2060a\u2060u\u2060d\u2060e\u2060/\u200Bs\u2060k\u2060i\u2060l\u2060l\u2060s",
  );
  expect(codeKeptTogether("mise run")).toBe(
    "m\u2060i\u2060s\u2060e r\u2060u\u2060n",
  );
});
