import { expect, test } from "bun:test";

import type { LinkEvent } from "./link";
import {
  failureOf,
  heardEvent,
  heardLine,
  rustLink,
  rustPairing,
  sayLine,
  type RustCalls,
} from "./rust";
import { memoryVault } from "./vault";

test("the owner's words and the assistant's replies become lines", () => {
  expect(
    heardLine('{"kind":"owner","text":"hi","files":[],"at":1}', "1"),
  ).toEqual({ id: "1", speaker: "owner", text: "hi", at: 1, quote: null });
  expect(heardLine('{"kind":"reply","text":"hello","files":[]}', "2")).toEqual({
    id: "2",
    speaker: "assistant",
    text: "hello",
    at: 0,
    quote: null,
  });
});

test("a line keeps the earlier line it answers", () => {
  expect(
    heardLine(
      '{"kind":"owner","text":"yes","at":5,"quote":{"by":"dotori","text":"ready?","at":4}}',
      "1",
    ),
  ).toEqual({
    id: "1",
    speaker: "owner",
    text: "yes",
    at: 5,
    quote: { by: "assistant", text: "ready?", at: 4 },
  });
  expect(
    heardLine('{"kind":"owner","text":"yes","quote":{"by":"cat"}}', "1")?.quote,
  ).toBeNull();
});

test("what is not a line of the conversation is passed over", () => {
  expect(heardLine('{"kind":"working","busy":true}', "1")).toBeNull();
  expect(heardLine('{"kind":"live"}', "1")).toBeNull();
  expect(heardLine('{"kind":"reply","text":3}', "1")).toBeNull();
  expect(heardLine("[]", "1")).toBeNull();
});

test("saying names the line it answers the way the PC reads it", () => {
  expect(JSON.parse(sayLine("hi", null))).toEqual({ kind: "say", text: "hi" });
  expect(
    JSON.parse(sayLine("yes", { by: "assistant", text: "ready?", at: 4 })),
  ).toEqual({
    kind: "say",
    text: "yes",
    quote: { by: "dotori", text: "ready?", at: 4 },
  });
});

test("the PC starting over reads as again, and other window news is passed", () => {
  expect(heardEvent('{"kind":"again"}', "1")).toEqual({ kind: "again" });
  expect(heardEvent('{"kind":"live"}', "1")).toBeNull();
  expect(heardEvent('{"kind":"reply","text":"hi","files":[]}', "3")).toEqual({
    kind: "line",
    line: { id: "3", speaker: "assistant", text: "hi", at: 0, quote: null },
  });
});

test("lines wait for the first listener instead of being dropped", async () => {
  const waiting = ['{"kind":"reply","text":"early","files":[]}'];
  const link = rustLink({
    say: () => true,
    next: () => Promise.resolve(waiting.shift()),
    close: () => {},
  });
  await Bun.sleep(5);
  const heard: LinkEvent[] = [];
  link.open((event) => heard.push(event));
  await Bun.sleep(5);
  expect(heard.map((event) => event.kind)).toEqual(["line", "closed"]);
});

function stubCalls(fail: unknown = null) {
  let made = 0;
  const calls: RustCalls = {
    newDevice(name) {
      made += 1;
      return { key: `key-${made}`, device: `phone-${made}`, name };
    },
    join(device) {
      return fail === null
        ? Promise.resolve({
            publicKey: `pc-of-${device.device}`,
            name: "Desk",
            address: "10.0.0.2:7000",
          })
        : Promise.reject(fail);
    },
    open: () =>
      Promise.resolve({
        say: () => true,
        next: () => Promise.resolve(undefined),
        close: () => {},
      }),
  };
  return { calls, made: () => made };
}

test("a phone is made once, kept, and joins as itself", async () => {
  const stub = stubCalls();
  const vault = memoryVault();
  const pairing = rustPairing(stub.calls, vault, "Phone");
  const [joined, link] = await Promise.all([
    pairing.join("dotori://x#y"),
    pairing.open({ key: "k", name: "Desk", address: "a" }),
  ]);
  expect(joined).toEqual({
    kind: "joined",
    pc: { key: "pc-of-phone-1", name: "Desk", address: "10.0.0.2:7000" },
  });
  expect(link).not.toBeNull();
  expect(stub.made()).toBe(1);
  await rustPairing(stub.calls, vault, "Phone").join("dotori://x#y");
  expect(stub.made()).toBe(1);
});

test("join failures are named by the link's error tag", async () => {
  for (const [tag, why] of [
    ["Unreadable", "unreadable"],
    ["OtherVersion", "other-version"],
    ["Refused", "refused"],
    ["Failed", "failed"],
  ] as const) {
    const pairing = rustPairing(stubCalls({ tag }).calls, memoryVault(), "P");
    expect(await pairing.join("c")).toEqual({ kind: "failed", why });
  }
  expect(failureOf(new Error("x"))).toBe("failed");
});

test("the kept PC lives in the vault", async () => {
  const vault = memoryVault();
  const pairing = rustPairing(stubCalls().calls, vault, "Phone");
  expect(await pairing.kept()).toBeNull();
  const pc = { key: "k", name: "Desk", address: "a" };
  await pairing.keep(pc);
  expect(await rustPairing(stubCalls().calls, vault, "Phone").kept()).toEqual(
    pc,
  );
});
