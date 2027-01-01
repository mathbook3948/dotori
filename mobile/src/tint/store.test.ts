import { expect, test } from "bun:test";
import { store } from "../store";
import { tokens } from "../theme.gen";
import { keepGround } from "./store";
import { tintOf } from "./tint";

test("the ground takes the look worn, and the device's only where none is", () => {
  const worn = store(tintOf(null));
  let darkens = () => {};
  const dusk = {
    matches: false,
    addEventListener(_kind: "change", then: () => void) {
      darkens = then;
    },
  };
  let ground: readonly string[] = [];
  keepGround(worn, dusk, (...painted) => {
    ground = painted;
  });
  const drawn = (theme: "acorn" | "forest", look: "light" | "dark") => [
    tokens.colors[theme][look].canvas,
    look,
  ];

  expect(ground).toEqual(drawn("acorn", "light"));
  worn.change(tintOf("acorn dark"));
  expect(ground).toEqual(drawn("acorn", "dark"));
  worn.change(tintOf("forest system"));
  expect(ground).toEqual(drawn("forest", "light"));
  dusk.matches = true;
  darkens();
  expect(ground).toEqual(drawn("forest", "dark"));
  worn.change(tintOf("forest light"));
  expect(ground).toEqual(drawn("forest", "light"));
});
