import { expect, test } from "bun:test";
import { deviceOf, memoryVault, pcOf } from "./vault";

test("a kept PC and device read back, and anything else reads as none", () => {
  const pc = { key: "ab".repeat(32), name: "Desk", address: "10.0.0.2:7000" };
  expect(pcOf(JSON.stringify(pc))).toEqual(pc);
  expect(pcOf(null)).toBeNull();
  expect(pcOf("not json")).toBeNull();
  expect(pcOf('{"key":"ab","name":"Desk"}')).toBeNull();
  expect(pcOf('"text"')).toBeNull();
  expect(pcOf('{"key":"AB","name":"Desk","address":"a"}')).toBeNull();
  const pair = `${"a".repeat(64)}:${"b".repeat(64)}`;
  const device = { key: pair, device: "phone-1", name: "Phone" };
  expect(deviceOf(JSON.stringify(device))).toEqual(device);
  expect(deviceOf('{"key":1,"device":"d","name":"n"}')).toBeNull();
  expect(deviceOf('{"key":"a:b","device":"d","name":"n"}')).toBeNull();
});

test("a memory vault keeps what it was given", async () => {
  const vault = memoryVault();
  expect(await vault.read("pc")).toBeNull();
  await vault.write("pc", "kept");
  expect(await vault.read("pc")).toBe("kept");
  await vault.forget("pc");
  expect(await vault.read("pc")).toBeNull();
});
