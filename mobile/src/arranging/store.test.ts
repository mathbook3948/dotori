import { expect, test } from "bun:test";
import { draggedBy, inOrder, movedTo } from "./order";
import { arrangingStore, shiftOf } from "./store";

const LAND_MS = 5;

const items = ["a", "b", "c", "d"].map((id) => ({ id }));

function opened() {
  const kept: (readonly string[])[] = [];
  const store = arrangingStore<{ readonly id: string }>((ids) => {
    kept.push(ids);
  });
  const idle = Promise.withResolvers<void>();
  const leave = store.subscribe(() => {
    if (store.snapshot() === null) {
      idle.resolve();
    }
  });
  return { store, kept, leave, landed: idle.promise };
}

test("an item moves by places and never past either end", () => {
  const ids = ["a", "b", "c"];
  expect(movedTo(ids, "a", 1)).toEqual(["b", "a", "c"]);
  expect(movedTo(ids, "c", -9)).toEqual(["c", "a", "b"]);
  expect(movedTo(ids, "b", 9)).toEqual(["a", "c", "b"]);
  expect(movedTo(ids, "gone", 1)).toEqual(ids);
});

test("items an order does not name come above the ones it does", () => {
  expect(inOrder(items, ["c", "gone", "a"]).map((item) => item.id)).toEqual([
    "b",
    "d",
    "c",
    "a",
  ]);
});

test("a dragged row stays within the list", () => {
  expect(draggedBy(500, 1, 4, 40)).toBe(80);
  expect(draggedBy(-500, 1, 4, 40)).toBe(-40);
  expect(draggedBy(7, 1, 4, 40)).toBe(7);
});

test("the rows a lifted one passes make room, and the order is kept once it lands", async () => {
  const { store, kept, leave, landed } = opened();
  expect(store.lift(items, "a")).toBe(true);
  expect(store.lift(items, "b")).toBe(false);
  expect(store.move(0)).toBe(false);
  expect(store.move(2)).toBe(true);
  expect(store.move(2)).toBe(false);
  const now = store.snapshot();
  if (now === null) {
    throw new Error("nothing is lifted");
  }
  expect(items.map((item) => shiftOf(now, item.id))).toEqual([2, -1, -1, 0]);
  store.land(LAND_MS, true);
  expect(store.move(1)).toBe(false);
  expect(kept).toEqual([]);
  await landed;
  expect(kept).toEqual([["b", "c", "a", "d"]]);
  leave();
});

test("a row put back where it was, or a drag the phone called off, keeps nothing", async () => {
  const still = opened();
  still.store.lift(items, "b");
  still.store.land(LAND_MS, true);
  await still.landed;
  expect(still.kept).toEqual([]);

  const off = opened();
  off.store.lift(items, "b");
  off.store.move(1);
  off.store.land(LAND_MS, false);
  await off.landed;
  expect(off.kept).toEqual([]);
});

test("a native view, which has the name of a listener but no listener, is left alone", () => {
  const heard: string[] = [];
  const arranging = arrangingStore<{ readonly id: string }>(() => {});
  arranging.stills({ addEventListener: undefined });
  arranging.stills({ addEventListener: (kind: string) => heard.push(kind) });
  expect(heard).toEqual(["touchmove"]);
});
