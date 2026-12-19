import { expect, test } from "bun:test";
import { OBJECT_PATH_MAX, withCmakeIn } from "./cmake";

const ROOT = 'apply plugin: "expo-root-project"\n';

test("every Android project's CMake shortens long object paths, once", () => {
  const once = withCmakeIn(ROOT);
  expect(once).toContain(`-DCMAKE_OBJECT_PATH_MAX=${OBJECT_PATH_MAX}`);
  expect(once).toContain("com.android.library");
  expect(once).toContain("com.android.application");
  expect(withCmakeIn(once)).toBe(once);
});
