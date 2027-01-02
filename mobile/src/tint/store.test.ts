import { expect, test } from "bun:test";
import { store } from "../store";
import { tokens } from "../theme.gen";
import { keepGround, type Ground } from "./store";
import { tintOf } from "./tint";

test("the ground takes the look worn, and the device's only where none is", () => {
  const worn = store(tintOf(null));
  const dusk = store(false);
  const grounds: Ground[] = [];
  keepGround(worn, dusk, (painted) => {
    grounds.push(painted);
  });
  const drawn = (theme: "acorn" | "forest", look: "light" | "dark") => ({
    canvas: tokens.colors[theme][look].canvas,
    scheme: look,
  });

  expect(grounds.at(-1)).toEqual(drawn("acorn", "light"));
  worn.change(tintOf("acorn dark"));
  expect(grounds.at(-1)).toEqual(drawn("acorn", "dark"));
  worn.change(tintOf("forest system"));
  expect(grounds.at(-1)).toEqual(drawn("forest", "light"));
  dusk.change(true);
  expect(grounds.at(-1)).toEqual(drawn("forest", "dark"));
  worn.change(tintOf("forest light"));
  expect(grounds.at(-1)).toEqual(drawn("forest", "light"));
});
