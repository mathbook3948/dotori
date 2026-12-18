import { expect, test } from "bun:test";

import { heardLine } from "./rust";

test("the owner's words and the assistant's replies become lines", () => {
  expect(
    heardLine('{"kind":"owner","text":"hi","files":[],"at":1}', "1"),
  ).toEqual({
    id: "1",
    speaker: "owner",
    text: "hi",
  });
  expect(
    heardLine('{"kind":"reply","text":"hello","files":[],"at":2}', "2"),
  ).toEqual({
    id: "2",
    speaker: "assistant",
    text: "hello",
  });
});

test("what is not a line of the conversation is passed over", () => {
  expect(heardLine('{"kind":"working","busy":true}', "1")).toBeNull();
  expect(heardLine('{"kind":"live"}', "1")).toBeNull();
  expect(heardLine('{"kind":"reply","text":3}', "1")).toBeNull();
  expect(heardLine("[]", "1")).toBeNull();
});
