import { expect, test } from "bun:test";
import { sheet } from "./store";

test("a sheet that leaves closes once, after it had time to move away", async () => {
  let closed = 0;
  let told = 0;
  const unsubscribe = sheet.subscribe(() => {
    told += 1;
  });
  sheet.leave("a", () => {
    closed += 1;
  });
  sheet.leave("a", () => {
    closed += 1;
  });
  expect(sheet.leaving("a")).toBe(true);
  expect(sheet.leaving("b")).toBe(false);
  expect(closed).toBe(0);
  await Bun.sleep(400);
  expect(sheet.leaving("a")).toBe(false);
  expect(closed).toBe(1);
  expect(told).toBe(2);
  unsubscribe();
});

test("a sheet leaves while another does, each on its own", async () => {
  const closed: string[] = [];
  sheet.leave("a", () => {
    closed.push("a");
  });
  sheet.leave("b", () => {
    closed.push("b");
  });
  expect(sheet.leaving("c")).toBe(false);
  await Bun.sleep(400);
  expect(closed).toEqual(["a", "b"]);
});
