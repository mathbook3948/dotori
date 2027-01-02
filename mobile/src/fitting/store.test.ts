import { expect, test } from "bun:test";
import { fitOf, keepFit, type Fit } from "./store";

const WHOLE = 850;

test("the page is as tall as what a keyboard leaves of the screen", () => {
  expect(fitOf({ height: 500, scale: 1, pageTop: 0 }, WHOLE)).toEqual({
    height: 500,
    top: 0,
  });
  expect(fitOf({ height: 500, scale: 1, pageTop: 300 }, WHOLE)).toEqual({
    height: 500,
    top: 300,
  });
});

test("bars that come and go, and fingers that zoom, leave the page as it is", () => {
  expect(fitOf({ height: WHOLE, scale: 1, pageTop: 0 }, WHOLE)).toBeNull();
  expect(fitOf({ height: 790, scale: 1, pageTop: 0 }, WHOLE)).toBeNull();
  expect(fitOf({ height: 425, scale: 2, pageTop: 200 }, WHOLE)).toBeNull();
});

test("the page follows the keyboard as it opens, moves and closes", () => {
  const heard = new Map<string, () => void>();
  const seen = {
    height: WHOLE,
    scale: 1,
    pageTop: 0,
    addEventListener: (kind: "resize" | "scroll", then: () => void) => {
      heard.set(kind, then);
    },
  };
  const fits: (Fit | null)[] = [];
  keepFit(
    seen,
    () => WHOLE,
    (fit) => fits.push(fit),
  );
  seen.height = 500;
  heard.get("resize")?.();
  seen.pageTop = 40;
  heard.get("scroll")?.();
  seen.height = WHOLE;
  heard.get("resize")?.();
  expect(fits).toEqual([
    { height: 500, top: 0 },
    { height: 500, top: 40 },
    null,
  ]);
});
