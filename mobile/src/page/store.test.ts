import { expect, test } from "bun:test";
import { sheet } from "./store";

test("a sheet that leaves closes once, after it had time to move away", async () => {
  let closed = 0;
  let told = 0;
  const unsubscribe = sheet.subscribe(() => {
    told += 1;
  });
  sheet.leave(() => {
    closed += 1;
  });
  sheet.leave(() => {
    closed += 1;
  });
  expect(sheet.leaving()).toBe(true);
  expect(closed).toBe(0);
  await Bun.sleep(400);
  expect(sheet.leaving()).toBe(false);
  expect(closed).toBe(1);
  expect(told).toBe(2);
  unsubscribe();
});
