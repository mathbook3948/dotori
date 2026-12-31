import { expect, test } from "bun:test";
import { backByEscape, type Key } from "./store";

const ESCAPE: Key = { key: "Escape", repeat: false, isComposing: false };

function keyboard() {
  const heard: ((key: Key) => void)[] = [];
  let busy = false;
  let left = 0;
  const back = backByEscape(
    {
      addEventListener: (_kind, then) => {
        heard.push(then);
      },
    },
    () => busy,
    () => {
      left += 1;
    },
  );
  return {
    back,
    press: (key: Partial<Key> = {}) => {
      for (const then of heard) {
        then({ ...ESCAPE, ...key });
      }
    },
    occupy: () => {
      busy = true;
    },
    left: () => left,
  };
}

test("Escape closes what opened last, and leaves the page once nothing takes it", () => {
  const { back, press, left } = keyboard();
  const closed: string[] = [];
  let open = true;
  back.addEventListener("hardwareBackPress", () => {
    closed.push("under");
    return false;
  });
  const over = back.addEventListener("hardwareBackPress", () => {
    if (open) {
      open = false;
      closed.push("over");
      return true;
    }
    return false;
  });
  press();
  expect(closed).toEqual(["over"]);
  expect(left()).toBe(0);
  over.remove();
  press();
  expect(closed).toEqual(["over", "under"]);
  expect(left()).toBe(1);
});

test("other keys, a held Escape and one that ends a composition close nothing", () => {
  const { press, left } = keyboard();
  press({ key: "Enter" });
  press({ repeat: true });
  press({ isComposing: true });
  expect(left()).toBe(0);
});

test("Escape is left alone while something else answers it", () => {
  const { press, occupy, left } = keyboard();
  occupy();
  press();
  expect(left()).toBe(0);
});
