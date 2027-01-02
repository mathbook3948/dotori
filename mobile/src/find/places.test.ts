import { expect, test } from "bun:test";
import { placesOf } from "./places";

test("every word is found, letter case aside", () => {
  expect(placesOf("Tea and more tea", "tea MORE")).toEqual([
    { from: 0, to: 3 },
    { from: 8, to: 12 },
    { from: 13, to: 16 },
  ]);
});

test("places that touch or overlap are one", () => {
  expect(placesOf("teapot", "tea eap pot")).toEqual([{ from: 0, to: 6 }]);
});

test("a letter that grows in lower case keeps its place", () => {
  expect(placesOf("\u0130 tea", "tea")).toEqual([{ from: 2, to: 5 }]);
});

test("a word kept together by joiners is found", () => {
  expect(placesOf("a t\u2060e\u2060a", "tea")).toEqual([{ from: 2, to: 7 }]);
});

test("nothing typed finds nothing", () => {
  expect(placesOf("tea", "  ")).toEqual([]);
});

test("a long text full of the word is marked all the way", () => {
  const places = placesOf("a b ".repeat(20_000), "a");
  expect(places).toHaveLength(20_000);
  expect(places.at(-1)).toEqual({ from: 79_996, to: 79_997 });
});
