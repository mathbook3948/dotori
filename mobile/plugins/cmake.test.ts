import { expect, test } from "bun:test";
import { OBJECT_PATH_MAX, withCmakeIn } from "./cmake";

const ROOT = `buildscript {
  dependencies {}
}

apply plugin: "expo-root-project"
apply plugin: "com.facebook.react.rootproject"
`;

test("every Android project's CMake shortens long object paths, once", () => {
  const once = withCmakeIn(ROOT);
  expect(once).toContain(`-DCMAKE_OBJECT_PATH_MAX=${OBJECT_PATH_MAX}`);
  expect(once).toContain("com.android.library");
  expect(once).toContain("com.android.application");
  expect(withCmakeIn(once)).toBe(once);
});

test("the CMake block lands before the root plugins evaluate the app", () => {
  const gradle = withCmakeIn(ROOT);
  const block = gradle.indexOf("subprojects {");
  expect(block).toBeGreaterThan(gradle.indexOf("buildscript {"));
  expect(block).toBeLessThan(
    gradle.indexOf('apply plugin: "expo-root-project"'),
  );
});

test("a root build file with no plugin to come before is refused", () => {
  expect(() => withCmakeIn("buildscript {}\n")).toThrow();
});
