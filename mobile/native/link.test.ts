import { afterAll, beforeAll, expect, test } from "bun:test";

import { join, newDeviceKey, open } from "../ffi/index";
import type { LinkEvent } from "../src/link/link";
import { rustLink } from "../src/link/rust";

const PC = new URL("../../target/debug/examples/pc", import.meta.url).pathname;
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
    const replied = new Promise<void>((done) => {
      link.open((event) => {
        heard.push(event);
        if (event.line.speaker === "assistant") {
          done();
        }
      });
    });
    link.say("hello from bun");
    await replied;

    expect(heard.map((event) => [event.line.speaker, event.line.text])).toEqual(
      [
        ["owner", "hello from bun"],
        ["assistant", "re: hello from bun"],
      ],
    );
  },
  WAIT_MS,
);
