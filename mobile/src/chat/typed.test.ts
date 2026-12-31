import { expect, test } from "bun:test";
import { asksToSend } from "./typed";

const ENTER = {
  key: "Enter",
  shiftKey: false,
  isComposing: false,
  keyCode: 13,
};

test("Enter alone sends, and with Shift or another key it does not", () => {
  expect(asksToSend(ENTER)).toBe(true);
  expect(asksToSend({ ...ENTER, shiftKey: true })).toBe(false);
  expect(asksToSend({ ...ENTER, key: "a", keyCode: 65 })).toBe(false);
});

test("Enter while a syllable is being composed does not send, also where only the key code says so", () => {
  expect(asksToSend({ ...ENTER, isComposing: true })).toBe(false);
  expect(asksToSend({ ...ENTER, keyCode: 229 })).toBe(false);
});
