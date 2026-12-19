import { expect, test } from "bun:test";
import type { Line, Link, LinkEvent, Quote } from "../link/link";
import { fakeLink } from "../link/fake";
import { dayName } from "./days";
import { chatStore } from "./store";

function line(id: string, speaker: Line["speaker"], text: string): Line {
  return { id, speaker, text, blocks: [], at: Number(id), quote: null };
}

function recordingLink() {
  const said: [string, Quote | null][] = [];
  let receiver: ((event: LinkEvent) => void) | null = null;
  let opened = 0;
  const link: Link = {
    open(receive) {
      opened += 1;
      receiver = receive;
      return () => {
        receiver = null;
      };
    },
    say(text, quote) {
      said.push([text, quote]);
      return true;
    },
    close() {
      receiver = null;
    },
  };
  return {
    link,
    said,
    opened: () => opened,
    isOpen: () => receiver !== null,
    send: (event: LinkEvent) => receiver?.(event),
  };
}

test("the link opens with the first listener and closes after the last one leaves", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  expect(fake.isOpen()).toBe(false);
  const leaveFirst = store.subscribe(() => {});
  const leaveSecond = store.subscribe(() => {});
  expect(fake.opened()).toBe(1);
  leaveFirst();
  expect(fake.isOpen()).toBe(true);
  leaveSecond();
  expect(fake.isOpen()).toBe(false);
});

test("lines from the link reach listeners as a new snapshot", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  let heard = 0;
  store.subscribe(() => {
    heard += 1;
  });
  const before = store.snapshot();
  fake.send({
    kind: "line",
    line: line("1", "assistant", "hi"),
  });
  expect(heard).toBe(1);
  expect(store.snapshot()).not.toBe(before);
  expect(store.snapshot().lines.map((line) => line.text)).toEqual(["hi"]);
});

test("the snapshot stays the same object until a line arrives", () => {
  const store = chatStore(recordingLink().link);
  expect(store.snapshot()).toBe(store.snapshot());
});

test("saying sends trimmed words and refuses blank ones", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  expect(store.say("  hello  ")).toBe(true);
  expect(store.say("   ")).toBe(false);
  expect(fake.said).toEqual([["hello", null]]);
});

test("the fake link echoes the owner and answers after a delay", async () => {
  const store = chatStore(fakeLink());
  store.subscribe(() => {});
  store.say("hello");
  expect(store.snapshot().lines.map((line) => line.speaker)).toEqual(["owner"]);
  await Bun.sleep(400);
  expect(
    store.snapshot().lines.map((line) => [line.speaker, line.text]),
  ).toEqual([
    ["owner", "hello"],
    ["assistant", "hello?"],
  ]);
});

test("a reply carries the quote of the line it answers, then the composer lets it go", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  const answered = line("7", "assistant", "ready?");
  store.reply(answered);
  expect(store.snapshot().replying).toBe(answered);
  expect(store.say("yes")).toBe(true);
  expect(fake.said).toEqual([
    ["yes", { by: "assistant", text: "ready?", at: 7 }],
  ]);
  expect(store.snapshot().replying).toBeNull();
});

test("a reply that the link refuses stays in the composer", () => {
  const store = chatStore({
    open: () => () => {},
    say: () => false,
    close: () => {},
  });
  store.reply(line("1", "owner", "hi"));
  expect(store.say("again")).toBe(false);
  expect(store.snapshot().replying?.id).toBe("1");
});

test("holding a line opens its menu, and replying or letting go closes it", () => {
  const store = chatStore(recordingLink().link);
  const held = line("1", "owner", "hi");
  const frame = { x: 1, y: 2, width: 3, height: 4 };
  store.hold(held, frame);
  expect(store.snapshot().held).toEqual({ line: held, frame });
  store.letGo();
  expect(store.snapshot().held).toBeNull();
  store.hold(held, frame);
  store.reply(held);
  expect(store.snapshot().held).toBeNull();
  expect(store.snapshot().replying).toBe(held);
  store.stopReplying();
  expect(store.snapshot().replying).toBeNull();
});

test("the PC sending everything again replaces the lines and keeps the reply", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  store.subscribe(() => {});
  const hi = line("1", "owner", "hi");
  fake.send({ kind: "line", line: hi });
  store.reply(hi);
  fake.send({ kind: "again" });
  fake.send({ kind: "line", line: hi });
  expect(store.snapshot()).toMatchObject({
    lines: [hi],
    replying: hi,
    held: null,
    working: false,
  });
});

test("the first line of each day carries its day, read when the lines change", () => {
  const fake = recordingLink();
  const now = new Date(2026, 11, 19, 12);
  const store = chatStore(fake.link, () => now);
  store.subscribe(() => {});
  const morning = { ...line("1", "owner", "hi"), at: now.getTime() - 1000 };
  const later = { ...line("2", "assistant", "hi?"), at: now.getTime() };
  fake.send({ kind: "line", line: morning });
  fake.send({ kind: "line", line: later });
  expect([...store.snapshot().days]).toEqual([["1", dayName(now, now)]]);
});

test("dotori at work shows until the PC says it stopped or starts over", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  const stop = store.subscribe(() => {});
  fake.send({ kind: "working", busy: true });
  expect(store.snapshot().working).toBe(true);
  fake.send({ kind: "working", busy: false });
  expect(store.snapshot().working).toBe(false);
  fake.send({ kind: "working", busy: true });
  fake.send({ kind: "again" });
  expect(store.snapshot().working).toBe(false);
  stop();
});
