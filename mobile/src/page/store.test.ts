import { expect, test } from "bun:test";
import { tokens } from "../theme.gen";
import { sheet } from "./store";

const DOWN_MS = Number.parseInt(tokens.motion.sheet.duration, 10) + 100;

function watched(name: string, seen: string[]) {
  return {
    lower() {
      seen.push(`${name} lower`);
    },
    dragged(moved: number) {
      seen.push(`${name} dragged ${moved}`);
    },
    dropped(moved: number, velocity: number, canceled: boolean) {
      seen.push(`${name} dropped ${moved} ${velocity} ${canceled}`);
    },
  };
}

test("a sheet that leaves goes down once and closes once, after it had time to move away", async () => {
  const seen: string[] = [];
  let closed = 0;
  sheet.raised("a", watched("a", seen));
  sheet.leave("a", () => {
    closed += 1;
  });
  sheet.leave("a", () => {
    closed += 1;
  });
  expect(sheet.leaving("a")).toBe(true);
  expect(sheet.leaving("b")).toBe(false);
  expect(seen).toEqual(["a lower"]);
  expect(closed).toBe(0);
  await Bun.sleep(DOWN_MS);
  expect(sheet.leaving("a")).toBe(false);
  expect(closed).toBe(1);
});

test("a sheet leaves while another does, each on its own", async () => {
  const seen: string[] = [];
  const closed: string[] = [];
  sheet.raised("a", watched("a", seen));
  sheet.raised("b", watched("b", seen));
  sheet.leave("a", () => {
    closed.push("a");
  });
  expect(seen).toEqual(["a lower"]);
  sheet.leave("b", () => {
    closed.push("b");
  });
  expect(sheet.leaving("c")).toBe(false);
  await Bun.sleep(DOWN_MS);
  expect(seen).toEqual(["a lower", "b lower"]);
  expect(closed).toEqual(["a", "b"]);
});

test("a drag reaches the sheet it is on until that sheet leaves", async () => {
  const seen: string[] = [];
  sheet.raised("a", watched("a", seen));
  sheet.raised("b", watched("b", seen));
  sheet.dragged("a", 40);
  sheet.dropped("a", 40, 120, false);
  sheet.leave("a", () => undefined);
  sheet.dragged("a", 80);
  sheet.dropped("a", 80, 0, true);
  expect(seen).toEqual(["a dragged 40", "a dropped 40 120 false", "a lower"]);
  await Bun.sleep(DOWN_MS);
});

test("a sheet that comes up again after it left goes down by its new way", async () => {
  const seen: string[] = [];
  sheet.raised("a", watched("first", seen));
  sheet.leave("a", () => undefined);
  await Bun.sleep(DOWN_MS);
  sheet.dragged("a", 10);
  sheet.raised("a", watched("second", seen));
  sheet.leave("a", () => undefined);
  await Bun.sleep(DOWN_MS);
  expect(seen).toEqual(["first lower", "second lower"]);
});
