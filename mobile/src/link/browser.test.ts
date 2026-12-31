import { expect, test } from "bun:test";
import { browserName } from "./browser";

test("a browser is named by its system and itself", () => {
  const safari = "Mozilla/5.0 (iPhone; CPU iPhone OS 19_1 like Mac OS X)";
  expect(browserName(`${safari} Version/19.1 Mobile/15E148 Safari/604.1`)).toBe(
    "iPhone Safari",
  );
  expect(browserName(`${safari} CriOS/140.0 Mobile/15E148 Safari/604.1`)).toBe(
    "iPhone Chrome",
  );
  const windows = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
  expect(browserName(`${windows} Chrome/140.0.0.0 Safari/537.36`)).toBe(
    "Windows Chrome",
  );
  expect(
    browserName(`${windows} Chrome/140.0.0.0 Safari/537.36 Edg/140.0`),
  ).toBe("Windows Edge");
  expect(browserName("unheard of")).toBe("Browser");
});
