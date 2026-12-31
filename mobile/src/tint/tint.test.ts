import { expect, test } from "bun:test";
import type { Persona } from "../link/link";
import { quietLink } from "../link/quiet";
import { heldShelf } from "../speech/shelving";
import { store } from "../store";
import { tintOf, tintStore, type Tint } from "./tint";

function persona(theme: string, look: string): Persona {
  return {
    name: "도토리",
    language: "ko",
    kind: "acorn",
    texture: "plain",
    body: "acorn",
    top: "bark",
    theme,
    look,
  };
}

function worn() {
  const { link, send } = quietLink();
  const shelf = heldShelf();
  const now = store<Tint>(tintOf(null));
  let over = 0;
  const stop = tintStore(link, now, shelf, () => {
    over += 1;
  }).subscribe(() => {});
  return {
    now,
    shelf,
    stop,
    over: () => over,
    hear: (theme: string, look: string) =>
      send({ kind: "persona", persona: persona(theme, look) }),
  };
}

test("a browser takes the PC's look at once, and its theme by starting over", () => {
  const { now, shelf, over, hear, stop } = worn();
  hear("acorn", "dark");
  expect(now.snapshot().look).toBe("dark");
  expect(over()).toBe(0);
  hear("forest", "dark");
  expect(over()).toBe(1);
  expect(tintOf(shelf.read())).toEqual({ theme: "forest", look: "dark" });
  stop();
});

test("the usual theme and look, and names this page does not know, change nothing", () => {
  const { now, shelf, over, hear, stop } = worn();
  hear("", "");
  hear("acorn", "system");
  expect(shelf.read()).toBeNull();
  hear("neon", "sepia");
  expect(now.snapshot()).toEqual({ theme: "acorn", look: "system" });
  expect(over()).toBe(0);
  stop();
});
