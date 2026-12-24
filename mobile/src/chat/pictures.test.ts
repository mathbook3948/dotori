import { expect, test } from "bun:test";
import {
  besideBy,
  dragEnd,
  dragStart,
  leaves,
  seenAmong,
  seenWaiting,
} from "./pictures";

test("a sideways swipe goes to the picture beside, and a short or slanted one stays", () => {
  expect(besideBy({ x: -80, y: 10 })).toBe(1);
  expect(besideBy({ x: 80, y: -10 })).toBe(-1);
  expect(besideBy({ x: -30, y: 0 })).toBe(0);
  expect(besideBy({ x: -80, y: 120 })).toBe(0);
});

test("only a long swipe down leaves the picture", () => {
  expect(leaves({ x: 10, y: 120 })).toBe(true);
  expect(leaves({ x: 10, y: 60 })).toBe(false);
  expect(leaves({ x: 10, y: -120 })).toBe(false);
  expect(leaves({ x: 200, y: 120 })).toBe(false);
});

test("a drag that began during a pinch or while zoomed never leaves or swipes to another picture", () => {
  expect(dragStart(1, false)).toBe("rest");
  expect(dragStart(2, false)).toBe("closer");
  expect(dragStart(1, true)).toBe("none");
  expect(dragStart(2, true)).toBe("none");
  expect(dragEnd("none", 1, { x: 0, y: 150 }, false)).toEqual({ kind: "stay" });
  expect(dragEnd("none", 1, { x: -120, y: 0 }, false)).toEqual({
    kind: "stay",
  });
  expect(dragEnd("closer", 1, { x: 0, y: 150 }, false)).toEqual({
    kind: "stay",
  });
  expect(dragEnd("closer", 2, { x: -120, y: 0 }, false)).toEqual({
    kind: "stay",
  });
  expect(dragEnd("rest", 1, { x: 0, y: 150 }, true)).toEqual({
    kind: "settle",
  });
  expect(dragEnd("rest", 1, { x: -120, y: 0 }, true)).toEqual({
    kind: "settle",
  });
  expect(dragEnd("rest", 1, { x: 0, y: 150 }, false)).toEqual({
    kind: "leave",
  });
  expect(dragEnd("rest", 1, { x: -80, y: 10 }, false)).toEqual({
    kind: "beside",
    by: 1,
  });
  expect(dragEnd("rest", 1, { x: 10, y: 40 }, false)).toEqual({
    kind: "settle",
  });
});

test("only the files the phone has a picture of are looked at", () => {
  const files = [
    { id: "a", name: "a.png" },
    { id: "b", name: "plan.pdf" },
    { id: "c", name: "c.jpg" },
  ];
  const pictures = new Map([
    ["a", "blob:a"],
    ["c", "blob:c"],
  ]);
  expect(seenAmong(files, pictures)).toEqual([
    { id: "a", name: "a.png", uri: "blob:a" },
    { id: "c", name: "c.jpg", uri: "blob:c" },
  ]);
});

test("only the pictures among the files waiting to be sent are looked at", () => {
  const draft = (id: string, image: boolean) => ({
    id,
    name: `${id}.bin`,
    data: "",
    size: 0,
    image,
    uri: `blob:${id}`,
  });
  expect(seenWaiting([draft("a", true), draft("b", false)])).toEqual([
    { id: "a", name: "a.bin", uri: "blob:a" },
  ]);
});
