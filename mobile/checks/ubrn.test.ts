import { expect, test } from "bun:test";
import { builtFrom, programIn } from "../tools/ubrn";

test("the generator's program is the one cargo says it built", () => {
  const messages = [
    JSON.stringify({ reason: "compiler-artifact", executable: null }),
    "",
    JSON.stringify({ reason: "compiler-artifact", executable: "/t/generator" }),
    JSON.stringify({ reason: "build-finished", success: true }),
  ].join("\n");
  expect(programIn(messages)).toBe("/t/generator");
  expect(programIn(JSON.stringify({ reason: "build-finished" }))).toBeNull();
});

test("a kept generator is built again when its lock or its place changes", () => {
  expect(builtFrom("/a/Cargo.toml", "lock 1")).toBe(
    builtFrom("/a/Cargo.toml", "lock 1"),
  );
  expect(builtFrom("/a/Cargo.toml", "lock 2")).not.toBe(
    builtFrom("/a/Cargo.toml", "lock 1"),
  );
  expect(builtFrom("/b/Cargo.toml", "lock 1")).not.toBe(
    builtFrom("/a/Cargo.toml", "lock 1"),
  );
});
