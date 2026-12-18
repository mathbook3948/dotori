import { afterAll, beforeAll, expect, test } from "bun:test";

import { join, newDeviceKey, open } from "../ffi/index";
import { PC } from "../ffi/pc";
import type { LinkEvent } from "../src/link/link";
import { rustLink } from "../src/link/rust";
import { quoteOf } from "../src/chat/quote";

const WAIT_MS = 10_000;

const pc = Bun.spawn([PC], { stdin: "pipe", stdout: "pipe" });
let code = "";

beforeAll(async () => {
  const reader = pc.stdout.getReader();
  const first = await reader.read();
  reader.releaseLock();
  const started: unknown = JSON.parse(new TextDecoder().decode(first.value));
  if (
    typeof started === "object" &&
    started !== null &&
    "code" in started &&
    typeof started.code === "string"
  ) {
    code = started.code;
  }
});

afterAll(() => {
  pc.kill();
});

test(
  "a phone joins the PC by code and talks to it through the Rust link",
  async () => {
    const device = { key: newDeviceKey(), device: "phone-e2e", name: "Phone" };

    const joined = await join(device, code);
    const line = await open(device, joined.publicKey, joined.address);
    const link = rustLink(line);
    const heard: LinkEvent[] = [];
    let wanted = 1;
    let heardEnough = () => {};
    link.open((event) => {
      heard.push(event);
      if (
        heard.filter((one) => one.line.speaker === "assistant").length >= wanted
      ) {
        heardEnough();
      }
    });
    function replied(count: number) {
      wanted = count;
      return new Promise<void>((done) => {
        heardEnough = done;
      });
    }

    const first = replied(1);
    link.say("hello from bun", null);
    await first;
    const answer = heard[1]?.line;
    if (answer === undefined) {
      throw new Error("the PC did not answer");
    }
    const second = replied(2);
    link.say("and again", quoteOf(answer));
    await second;

    expect(heard.map((event) => [event.line.speaker, event.line.text])).toEqual(
      [
        ["owner", "hello from bun"],
        ["assistant", "re: hello from bun"],
        ["owner", "and again"],
        ["assistant", "re: and again"],
      ],
    );
    expect(answer.at).toBeGreaterThan(0);
    expect(heard[2]?.line.quote).toEqual({
      by: "assistant",
      text: "re: hello from bun",
      at: answer.at,
    });
    const waiting = line.next();
    link.close();
    expect(await waiting).toBeUndefined();
    expect(link.say("after closing", null)).toBe(false);
  },
  WAIT_MS,
);
