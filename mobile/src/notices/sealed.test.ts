import { expect, test } from "bun:test";
import { openedPreview, sealedOf } from "./sealed";

test("the sealed words are found however the push service passed the data", () => {
  expect(sealedOf({ data: { sealed: "abc" } })).toBe("abc");
  expect(
    sealedOf({ data: { dataString: JSON.stringify({ sealed: "def" }) } }),
  ).toBe("def");
  expect(sealedOf({ data: { body: JSON.stringify({ sealed: "ghi" }) } })).toBe(
    "ghi",
  );
});

test("a push without sealed words is passed by", () => {
  expect(sealedOf(null)).toBeNull();
  expect(sealedOf({ data: { body: "plain words" } })).toBeNull();
  expect(sealedOf({ data: { sealed: 7 } })).toBeNull();
  expect(sealedOf({ notification: {} })).toBeNull();
});

test("an opened notice reads back as a preview", () => {
  expect(openedPreview('{"tag":"reply","title":"도토리","body":"네"}')).toEqual(
    {
      tag: "reply",
      title: "도토리",
      body: "네",
    },
  );
  expect(openedPreview(undefined)).toBeNull();
  expect(openedPreview('{"tag":"reply"}')).toBeNull();
});
