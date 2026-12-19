import { expect, test } from "bun:test";
import { CMAKE, withCmakeIn } from "./cmake";

const ROOT = 'apply plugin: "expo-root-project"\n';

test("every Android project gets the newer CMake, once", () => {
  const once = withCmakeIn(ROOT);
  expect(once).toContain(`cmake.version = "${CMAKE}"`);
  expect(once).toContain("com.android.library");
  expect(once).toContain("com.android.application");
  expect(withCmakeIn(once)).toBe(once);
});
