import { expect, test } from "bun:test";
import { deedOf, typingOn, type Key } from "./store";

function key(name: string, held: Partial<Key> = {}): Key {
  return {
    key: name,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    preventDefault: () => {},
    ...held,
  };
}

test("letters, a letter being composed and a paste write", () => {
  expect(deedOf(key("a"))).toBe("write");
  expect(deedOf(key("Process"))).toBe("write");
  expect(deedOf(key("v", { ctrlKey: true }))).toBe("write");
  expect(deedOf(key("V", { metaKey: true }))).toBe("write");
});

test("the find shortcut finds", () => {
  expect(deedOf(key("f", { ctrlKey: true }))).toBe("find");
  expect(deedOf(key("f", { metaKey: true }))).toBe("find");
});

test("a space, a named key and any other shortcut do nothing", () => {
  expect(deedOf(key(" "))).toBeNull();
  expect(deedOf(key("Enter"))).toBeNull();
  expect(deedOf(key("c", { ctrlKey: true }))).toBeNull();
  expect(deedOf(key("f", { ctrlKey: true, altKey: true }))).toBeNull();
  expect(deedOf(key("d", { altKey: true }))).toBeNull();
});

test("a key does its deed only while that is free, and nothing once left", () => {
  let heard: ((pressed: Key) => void) | null = null;
  let free = false;
  const done: string[] = [];
  const leave = typingOn(
    {
      addEventListener: (_kind, then) => {
        heard = then;
      },
      removeEventListener: () => {
        heard = null;
      },
    },
    { write: () => free, find: () => true },
    {
      write: () => {
        done.push("write");
      },
      find: () => {
        done.push("find");
      },
    },
  ).subscribe(() => {});
  const press = (pressed: Key) => heard?.(pressed);
  press(key("a"));
  expect(done).toEqual([]);
  free = true;
  press(key("a"));
  press(key("f", { ctrlKey: true }));
  expect(done).toEqual(["write", "find"]);
  leave();
  press(key("a"));
  expect(done).toEqual(["write", "find"]);
});
