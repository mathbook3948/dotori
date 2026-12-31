import { expect, test } from "bun:test";
import {
  LIFT,
  heldPlace,
  menuPlace,
  pointerPlace,
  type HeldPlace,
  type Size,
} from "./held";

const MENU: Size = { width: 220, height: 140 };
const SCREEN = { width: 390, band: { top: 60, bottom: 810 } };
const TOUCH = { x: 100, y: 400 };

function bubble(y: number, height: number, x = 16, width = 300) {
  return { frame: { x, y, width, height }, touch: TOUCH };
}

function apart(place: HeldPlace, height: number): boolean {
  const grown = (height * (LIFT - 1)) / 2;
  const start = place.bubble.top - grown;
  const end = place.bubble.top + height + grown;
  return (
    place.lifts &&
    start >= SCREEN.band.top &&
    end <= SCREEN.band.bottom &&
    (place.menu.top >= end || place.menu.top + MENU.height <= start)
  );
}

function inside(place: HeldPlace): boolean {
  return (
    place.menu.top >= SCREEN.band.top &&
    place.menu.top + MENU.height <= SCREEN.band.bottom &&
    place.menu.left >= 0 &&
    place.menu.left + MENU.width <= SCREEN.width
  );
}

test("a short bubble stays where it is with the menu right under it", () => {
  const place = heldPlace(bubble(200, 80), "assistant", MENU, SCREEN);
  expect(place.bubble.top).toBe(200);
  expect(place.menu.top).toBeGreaterThan(280);
  expect(place.menu.top).toBeLessThan(310);
  expect(place.menu.left).toBe(16);
});

test("the owner's menu lines up with the right edge of their bubble", () => {
  const place = heldPlace(bubble(200, 80, 174, 200), "owner", MENU, SCREEN);
  expect(place.menu.left + MENU.width).toBe(374);
});

test("a bubble by the bottom keeps its place and the menu goes over it", () => {
  const place = heldPlace(bubble(700, 80), "assistant", MENU, SCREEN);
  expect(place.bubble.top).toBe(700);
  expect(place.menu.top + MENU.height).toBeLessThan(700);
  expect(inside(place)).toBe(true);
});

test("a bubble with room on neither side moves up to make room under it", () => {
  const place = heldPlace(bubble(150, 540), "assistant", MENU, SCREEN);
  expect(place.bubble.top).toBeLessThan(150);
  expect(place.bubble.top).toBeGreaterThanOrEqual(SCREEN.band.top);
  expect(apart(place, 540)).toBe(true);
  expect(inside(place)).toBe(true);
});

test("a bubble cut by an edge of the room comes wholly into it", () => {
  const top = heldPlace(bubble(20, 200), "assistant", MENU, SCREEN);
  expect(top.bubble.top).toBeGreaterThanOrEqual(SCREEN.band.top);
  expect(apart(top, 200)).toBe(true);
  const bottom = heldPlace(bubble(700, 200), "assistant", MENU, SCREEN);
  expect(bottom.bubble.top + 200).toBeLessThanOrEqual(SCREEN.band.bottom);
  expect(apart(bottom, 200)).toBe(true);
  expect(inside(bottom)).toBe(true);
});

test("a bubble taller than the room stays put and the menu opens by the finger", () => {
  const place = heldPlace(bubble(-900, 2400), "assistant", MENU, SCREEN);
  expect(place.bubble.top).toBe(-900);
  expect(place.lifts).toBe(false);
  expect(place.menu.top).toBeGreaterThan(TOUCH.y);
  expect(place.menu.top).toBeLessThan(TOUCH.y + 40);
  expect(place.menu.left).toBeLessThan(TOUCH.x);
  expect(place.menu.left + MENU.width).toBeGreaterThan(TOUCH.x);
  expect(inside(place)).toBe(true);
});

test("by the finger the menu never leaves the room, whichever corner is touched", () => {
  for (const touch of [
    { x: 2, y: 62 },
    { x: 388, y: 62 },
    { x: 2, y: 808 },
    { x: 388, y: 808 },
  ]) {
    const place = heldPlace(
      { frame: { x: 16, y: -900, width: 300, height: 2400 }, touch },
      "owner",
      MENU,
      SCREEN,
    );
    expect(inside(place)).toBe(true);
  }
});

test("a touch low in a tall bubble opens the menu over the finger", () => {
  const place = heldPlace(
    {
      frame: { x: 16, y: -900, width: 300, height: 2400 },
      touch: { x: 200, y: 780 },
    },
    "assistant",
    MENU,
    SCREEN,
  );
  expect(place.menu.top + MENU.height).toBeLessThan(780);
});

test("a bubble that fills the room alone comes wholly into it, the menu by the finger", () => {
  const place = heldPlace(bubble(-100, 700), "assistant", MENU, SCREEN);
  expect(place.lifts).toBe(false);
  expect(place.bubble.top).toBeGreaterThanOrEqual(SCREEN.band.top);
  expect(place.bubble.top + 700).toBeLessThanOrEqual(SCREEN.band.bottom);
  expect(inside(place)).toBe(true);
});

test("a menu opens under the press, above it when there is no room, and inside the screen", () => {
  const menu = { width: 220, height: 96 };
  const screen = { width: 400, band: { top: 50, bottom: 800 } };
  const under = menuPlace({ x: 200, y: 300 }, menu, screen);
  expect(under.left).toBe(90);
  expect(under.top).toBeGreaterThan(300);
  const over = menuPlace({ x: 390, y: 780 }, menu, screen);
  expect(over.left + menu.width).toBeLessThan(400);
  expect(over.top + menu.height).toBeLessThan(780);
});

test("a menu opened with the mouse starts at the pointer and stays inside the window", () => {
  const screen = { width: 1200, height: 800 };
  expect(pointerPlace({ x: 300, y: 200 }, MENU, screen)).toEqual({
    left: 300,
    top: 200,
  });
  const cornered = pointerPlace({ x: 1190, y: 790 }, MENU, screen);
  expect(cornered.left + MENU.width).toBeLessThan(screen.width);
  expect(cornered.top + MENU.height).toBeLessThan(screen.height);
});
