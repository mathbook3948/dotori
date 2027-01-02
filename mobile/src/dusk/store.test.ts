import { expect, test } from "bun:test";
import { duskStore } from "./store";

const SURE_MS = 10;

function phone(dark: boolean) {
  const heard: (() => void)[] = [];
  const query = {
    matches: dark,
    addEventListener: (_kind: "change", then: () => void) => heard.push(then),
  };
  const page = {
    visibilityState: "visible",
    addEventListener: (_kind: "visibilitychange", then: () => void) =>
      heard.push(then),
  };
  const dusk = duskStore(query, page, SURE_MS);
  const seen: boolean[] = [];
  dusk.subscribe(() => seen.push(dusk.snapshot()));
  const tell = () => heard.forEach((then) => then());
  return {
    dusk,
    seen,
    turn(matches: boolean) {
      query.matches = matches;
      tell();
    },
    show(visibilityState: "visible" | "hidden") {
      page.visibilityState = visibilityState;
      tell();
    },
  };
}

test("a phone that turns light while the page is away, and back as it returns, leaves it dark", async () => {
  const { dusk, seen, turn, show } = phone(true);
  turn(false);
  show("hidden");
  turn(true);
  turn(false);
  await Bun.sleep(SURE_MS * 3);
  show("visible");
  turn(true);
  await Bun.sleep(SURE_MS * 3);
  expect(seen).toEqual([]);
  expect(dusk.snapshot()).toBe(true);
});

test("a phone turned light for good turns the page, also when it turned while away", async () => {
  const { seen, turn, show } = phone(true);
  turn(false);
  await Bun.sleep(SURE_MS * 3);
  show("hidden");
  turn(true);
  show("visible");
  await Bun.sleep(SURE_MS * 3);
  expect(seen).toEqual([false, true]);
});
