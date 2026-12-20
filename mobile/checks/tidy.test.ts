import { expect, test } from "bun:test";
import { foreignSources, manifestProblems, strayEntries } from "./tidy";

test("a dependency missing from the list is refused, wherever it is declared", () => {
  expect(
    manifestProblems(
      { dependencies: { react: "19" }, devDependencies: { vitest: "4" } },
      "react\n",
    ),
  ).toEqual(["vitest is not listed in guards/mobile-deps.txt"]);
});

test("scripts are refused, so `bun fmt` and `bun check` always run bun's own tools", () => {
  expect(
    manifestProblems({ scripts: { fmt: "prettier --write ." } }, ""),
  ).toHaveLength(1);
});

test("an unknown package.json field is refused", () => {
  expect(manifestProblems({ name: "x", jest: {} }, "")).toEqual([
    "package.json has the field `jest`, which is not one of name, private, main, workspaces, dependencies, devDependencies",
  ]);
});

test("top-level entries must be listed, and each is reported once", () => {
  expect(
    strayEntries(
      ["src/a.ts", "package-lock.json", "notes/a.md", "notes/b.md"],
      "src\n",
    ),
  ).toEqual([
    "mobile/package-lock.json is not listed in guards/mobile-entries.txt",
    "mobile/notes is not listed in guards/mobile-entries.txt",
  ]);
});

test("every folder but the built link holds only TypeScript, besides native code where the native builds read it, so no file slips past the guards", () => {
  expect(
    foreignSources([
      "app/index.tsx",
      "app/probe.js",
      "src/a.ts",
      "src/b.mjs",
      "tools/c.jsx",
      "plugins/d.js",
      "link/package.json",
      "app.json",
      "modules/stay/android/src/main/java/Stay.kt",
      "modules/stay/expo-module.config.json",
      "modules/stay/index.js",
      "plugins/notice/Sealed.swift",
      "plugins/notice/Info.plist",
      "src/Sneaky.swift",
    ]),
  ).toEqual([
    "mobile/app/probe.js is not TypeScript: the guards, the type checker and the compiler check read only .ts and .tsx",
    "mobile/src/b.mjs is not TypeScript: the guards, the type checker and the compiler check read only .ts and .tsx",
    "mobile/tools/c.jsx is not TypeScript: the guards, the type checker and the compiler check read only .ts and .tsx",
    "mobile/plugins/d.js is not TypeScript: the guards, the type checker and the compiler check read only .ts and .tsx",
    "mobile/modules/stay/index.js is not TypeScript: the guards, the type checker and the compiler check read only .ts and .tsx",
    "mobile/src/Sneaky.swift is not TypeScript: the guards, the type checker and the compiler check read only .ts and .tsx",
  ]);
});

test("the only workspace is the Rust link's turbo module", () => {
  expect(manifestProblems({ workspaces: ["link"] }, "")).toEqual([]);
  expect(manifestProblems({ workspaces: ["link", "other"] }, "")).toHaveLength(
    1,
  );
});
