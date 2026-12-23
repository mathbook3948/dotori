import { expect, test } from "bun:test";
import { deviceOf, memoryVault, pcsOf } from "./vault";

test("a kept PC and device read back, and anything else reads as none", () => {
  const pc = {
    key: "ab".repeat(32),
    name: "Desk",
    addresses: ["10.0.0.2:7000"],
  };
  const other = { ...pc, key: "cd".repeat(32), addresses: ["b:1", "c:1"] };
  expect(pcsOf(JSON.stringify([pc, other]))).toEqual([pc, other]);
  expect(pcsOf(JSON.stringify([other, { ...pc, addresses: [1] }]))).toEqual([
    other,
  ]);
  expect(pcsOf(null)).toEqual([]);
  expect(pcsOf("not json")).toEqual([]);
  expect(pcsOf('{"key":"ab","name":"Desk"}')).toEqual([]);
  expect(pcsOf('"text"')).toEqual([]);
  expect(pcsOf('{"key":"AB","name":"Desk","address":"a"}')).toEqual([]);
  const pair = `${"a".repeat(64)}:${"b".repeat(64)}`;
  const device = { key: pair, device: "phone-1", name: "Phone" };
  expect(deviceOf(JSON.stringify(device))).toEqual(device);
  expect(deviceOf('{"key":1,"device":"d","name":"n"}')).toBeNull();
  expect(deviceOf('{"key":"a:b","device":"d","name":"n"}')).toBeNull();
});

test("the one PC an earlier app kept reads as a list of it", () => {
  const key = "ab".repeat(32);
  expect(pcsOf(`{"key":"${key}","name":"Desk","address":"a:1"}`)).toEqual([
    { key, name: "Desk", addresses: ["a:1"] },
  ]);
});

test("a memory vault keeps what it was given", async () => {
  const vault = memoryVault();
  expect(await vault.read("pc")).toBeNull();
  await vault.write("pc", "kept");
  expect(await vault.read("pc")).toBe("kept");
  await vault.forget("pc");
  expect(await vault.read("pc")).toBeNull();
});
