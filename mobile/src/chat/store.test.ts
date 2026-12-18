import { expect, test } from "bun:test";
import type { Link, LinkEvent } from "../link/link";
import { fakeLink } from "../link/fake";
import { chatStore } from "./store";

function recordingLink() {
  const said: string[] = [];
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
    say(text) {
      said.push(text);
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
    line: { id: "1", speaker: "assistant", text: "hi" },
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
  expect(fake.said).toEqual(["hello"]);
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
