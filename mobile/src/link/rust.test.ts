import { expect, test } from "bun:test";

import { plainBlocks } from "./blocks";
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
import { DEVICE, memoryVault, PC, type Vault } from "./vault";

const read = plainBlocks;

test("the owner's words and the assistant's replies become lines", () => {
  expect(
    heardLine('{"kind":"owner","text":"hi","files":[],"at":1}', "1", read),
  ).toEqual({
    id: "1",
    speaker: "owner",
    text: "hi",
    blocks: plainBlocks("hi"),
    at: 1,
    quote: null,
  });
  expect(
    heardLine('{"kind":"reply","text":"hello","files":[]}', "2", read),
  ).toEqual({
    id: "2",
    speaker: "assistant",
    text: "hello",
    blocks: plainBlocks("hello"),
    at: 0,
    quote: null,
  });
});

test("a line keeps the earlier line it answers", () => {
  expect(
    heardLine(
      '{"kind":"owner","text":"yes","at":5,"quote":{"by":"dotori","text":"ready?","at":4}}',
      "1",
      read,
    ),
  ).toEqual({
    id: "1",
    speaker: "owner",
    text: "yes",
    blocks: plainBlocks("yes"),
    at: 5,
    quote: { by: "assistant", text: "ready?", at: 4 },
  });
  expect(
    heardLine('{"kind":"owner","text":"yes","quote":{"by":"cat"}}', "1", read)
      ?.quote,
  ).toBeNull();
});

test("what is not a line of the conversation is passed over", () => {
  expect(heardLine('{"kind":"working","busy":true}', "1", read)).toBeNull();
  expect(heardLine('{"kind":"live"}', "1", read)).toBeNull();
  expect(heardLine('{"kind":"reply","text":3}', "1", read)).toBeNull();
  expect(heardLine("[]", "1", read)).toBeNull();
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
  expect(heardEvent('{"kind":"again"}', "1", read)).toEqual({ kind: "again" });
  expect(heardEvent('{"kind":"live"}', "1", read)).toBeNull();
  expect(
    heardEvent('{"kind":"reply","text":"hi","files":[]}', "3", read),
  ).toEqual({
    kind: "line",
    line: {
      id: "3",
      speaker: "assistant",
      text: "hi",
      blocks: plainBlocks("hi"),
      at: 0,
      quote: null,
    },
  });
});

test("lines wait for the first listener instead of being dropped", async () => {
  const waiting = ['{"kind":"reply","text":"early","files":[]}'];
  const link = rustLink(
    {
      say: () => true,
      next: () => Promise.resolve(waiting.shift()),
      close: () => {},
    },
    read,
  );
  await Bun.sleep(5);
  const heard: LinkEvent[] = [];
  link.open((event) => heard.push(event));
  await Bun.sleep(5);
  expect(heard.map((event) => event.kind)).toEqual(["line", "closed"]);
});

const PAIR = `${"1".repeat(64)}:${"2".repeat(64)}`;

function stubCalls(fail: unknown = null) {
  let made = 0;
  const calls: RustCalls = {
    newDevice(name) {
      made += 1;
      return { key: PAIR, device: `phone-${made}`, name };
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
      fail === null
        ? Promise.resolve({
            say: () => true,
            next: () => Promise.resolve(undefined),
            close: () => {},
          })
        : Promise.reject(fail),
    blocks: () => "[]",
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
  expect(link.kind).toBe("opened");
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
  await pairing.join("c");
  const pc = { key: "a".repeat(64), name: "Desk", address: "a" };
  await pairing.keep(pc);
  expect(await rustPairing(stubCalls().calls, vault, "Phone").kept()).toEqual(
    pc,
  );
});

test("a PC that cannot be opened says why", async () => {
  const pairing = rustPairing(
    stubCalls({ tag: "OtherVersion" }).calls,
    memoryVault(),
    "Phone",
  );
  expect(await pairing.open({ key: "k", name: "Desk", address: "a" })).toEqual({
    kind: "failed",
    why: "other-version",
  });
});

test("a vault that failed once is tried again", async () => {
  const kept = memoryVault();
  let broken = true;
  const vault: Vault = {
    read: kept.read,
    forget: kept.forget,
    write(name, value) {
      if (broken) {
        broken = false;
        return Promise.reject(new Error("locked"));
      }
      return kept.write(name, value);
    },
  };
  const pairing = rustPairing(stubCalls().calls, vault, "Phone");
  expect(await pairing.join("c")).toEqual({ kind: "failed", why: "failed" });
  expect((await pairing.join("c")).kind).toBe("joined");
});

test("a kept device that cannot be read starts the phone over", async () => {
  const vault = memoryVault();
  await vault.write(DEVICE, '{"key":"broken","device":"d","name":"n"}');
  await vault.write(
    PC,
    JSON.stringify({ key: "a".repeat(64), name: "D", address: "a" }),
  );
  const stub = stubCalls();
  const pairing = rustPairing(stub.calls, vault, "Phone");
  expect(await pairing.kept()).toBeNull();
  expect(await vault.read(PC)).toBeNull();
  expect(await vault.read(DEVICE)).toBeNull();
  await pairing.join("c");
  expect(stub.made()).toBe(1);
});

test("the PC at work reads as working, and anything but true as not", () => {
  expect(heardEvent('{"kind":"working","busy":true}', "1", read)).toEqual({
    kind: "working",
    busy: true,
  });
  expect(heardEvent('{"kind":"working"}', "1", read)).toEqual({
    kind: "working",
    busy: false,
  });
});
