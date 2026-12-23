import { expect, test } from "bun:test";
import { menuStore } from "./store";

function backs() {
  const handles = new Set<() => boolean>();
  return {
    back: {
      addEventListener(_kind: "hardwareBackPress", handle: () => boolean) {
        handles.add(handle);
        return { remove: () => handles.delete(handle) };
      },
    },
    press: () => [...handles].some((handle) => handle()),
    count: () => handles.size,
  };
}

test("the menu opens and closes, telling listeners only of changes", () => {
  const menu = menuStore(backs().back);
  let heard = 0;
  const leave = menu.subscribe(() => {
    heard += 1;
  });
  expect(menu.snapshot()).toBe(false);
  menu.open(() => {});
  menu.open(() => {});
  expect(menu.snapshot()).toBe(true);
  menu.close();
  expect(menu.snapshot()).toBe(false);
  expect(heard).toBe(2);
  menu.open(() => {});
  leave();
  expect(menu.snapshot()).toBe(false);
});

test("back closes an open menu the way it was told to, and is passed on when it is shut", () => {
  const back = backs();
  const menu = menuStore(back.back);
  const leave = menu.subscribe(() => {});
  expect(back.press()).toBe(false);
  let shut = 0;
  menu.open(() => {
    shut += 1;
  });
  expect(back.press()).toBe(true);
  expect(menu.snapshot()).toBe(false);
  expect(shut).toBe(1);
  menu.open(() => {});
  menu.close();
  expect(back.press()).toBe(false);
  expect(shut).toBe(1);
  leave();
  expect(back.count()).toBe(0);
});

test("a menu that starts open has no way to slide shut yet, so back is passed on and it stays open", () => {
  const back = backs();
  const menu = menuStore(back.back, true);
  const leave = menu.subscribe(() => {});
  expect(menu.snapshot()).toBe(true);
  expect(back.press()).toBe(false);
  expect(menu.snapshot()).toBe(true);
  menu.close();
  expect(menu.snapshot()).toBe(false);
  leave();
});
