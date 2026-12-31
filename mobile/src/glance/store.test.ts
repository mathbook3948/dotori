import { expect, test } from "bun:test";
import type { Glance } from "../link/link";
import { quietLink } from "../link/quiet";
import { glanceStore } from "./store";

const GLANCE: Glance = {
  coming: [{ id: "tea", title: "Tea", under: "9:00" }],
  learned: [],
  changed: [],
};

function glancing() {
  const asked = { times: 0 };
  const { link, send } = quietLink({
    glance() {
      asked.times += 1;
      return true;
    },
  });
  return { store: glanceStore(link), asked, send };
}

test("what the drawer shows is asked for when it is drawn, and again when it opens", () => {
  const { store, asked, send } = glancing();
  const leave = store.subscribe(() => {});
  expect(asked.times).toBe(1);
  expect(store.snapshot()).toBeNull();
  send({ kind: "glance", glance: GLANCE });
  expect(store.snapshot()).toEqual(GLANCE);
  store.refresh();
  expect(asked.times).toBe(2);
  leave();
});

test("a drawer that shows none of it asks the PC nothing", () => {
  const { store, asked } = glancing();
  store.refresh();
  expect(asked.times).toBe(0);
});
