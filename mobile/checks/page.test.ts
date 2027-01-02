import { expect, test } from "bun:test";
import { bindgenOf, packagesIn, pageOf, sourcesOf } from "../tools/page";

test("the page starts the Rust link before the app", () => {
  const html = `<head><meta name="viewport" content="width=device-width"></head><body><script src="/_expo/app.js" defer></script></body>`;
  const page = pageOf(html);
  expect(page).toContain('<meta name="dotori-app" content="/_expo/app.js">');
  expect(page).toContain('<script type="module" src="/start.js"></script>');
  expect(page).not.toContain("defer");
  expect(page).toContain('content="width=device-width, viewport-fit=cover"');
  expect(page).toMatch(/<body><script>.*dotori\.tint.*<\/script>/s);
  expect(() => pageOf("<head></head>")).toThrow();
});

test("the packages a build is made of are named once, by the folder they are in", () => {
  expect(
    packagesIn([
      "/node_modules/react/index.js",
      "/node_modules/react/jsx-runtime.js",
      "/node_modules/@expo/ui/src/index.ts",
      "/node_modules/a/node_modules/b/b.js",
      "\\node_modules\\expo\\src\\Expo.ts",
      "/src/Home.tsx",
      null,
    ]),
  ).toEqual([
    "/node_modules/@expo/ui",
    "/node_modules/a/node_modules/b",
    "/node_modules/expo",
    "/node_modules/react",
  ]);
});

test("the sources of a map are found in its sections too", () => {
  expect(
    sourcesOf({
      sections: [
        { map: { sources: ["/a.js"] } },
        { map: { sources: ["/b.js"] } },
      ],
    }),
  ).toEqual(["/a.js", "/b.js"]);
  expect(sourcesOf({ sources: ["/c.js"] })).toEqual(["/c.js"]);
});

test("the bindings are made with the version of wasm-bindgen the crate pins", () => {
  expect(bindgenOf('serde_json = "1"\nwasm-bindgen = "=0.2.130"\n')).toBe(
    "0.2.130",
  );
  expect(() => bindgenOf('wasm-bindgen = "0.2"\n')).toThrow();
});
