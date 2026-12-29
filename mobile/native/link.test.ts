import { afterAll, beforeAll, expect, test } from "bun:test";

import {
  blocks,
  join,
  newDevice,
  newSeal,
  open,
  openNotice,
  openWords,
  sealWords,
  typed,
} from "../ffi/index";
import { PC } from "../ffi/pc";
import { blocksOf } from "../src/link/blocks";
import type { KnownPc, Line, Link, LinkEvent } from "../src/link/link";
import { rustPairing, type RustCalls } from "../src/link/rust";
import {
  SAMPLE_BLOCKS,
  SAMPLE_CODE_BLOCKS,
  SAMPLE_CODE_TEXT,
  SAMPLE_LINK_BLOCKS,
  SAMPLE_LINK_PAGE,
  SAMPLE_LINK_TEXT,
  SAMPLE_TEXT,
  sampleTyped,
} from "../src/link/sample";
import { memoryDrawer } from "../src/link/shelf";
import { memoryVault } from "../src/link/vault";
import { quoteOf } from "../src/chat/quote";
import { openedPreview } from "../src/notices/sealed";
import { FAKE_SEAL } from "../src/link/fake";

const WAIT_MS = 10_000;
const DOT =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";
const CALLS: RustCalls = {
  newDevice,
  join,
  open,
  blocks,
  typed,
  newSeal,
  sealWords,
  openWords,
};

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

function listened(link: Link) {
  const heard: Line[] = [];
  const kept: { readonly id: string; readonly path: string }[] = [];
  let wanted = "";
  let heardIt = () => {};
  const pcs: KnownPc[] = [];
  link.open((event) => {
    if (event.kind === "pcs") {
      pcs.push(...event.pcs);
    }
    if (event.kind === "kept") {
      kept.push(...event.files);
    }
    if (event.kind !== "line") {
      return;
    }
    heard.push(event.line);
    if (event.line.text === wanted) {
      heardIt();
    }
  });
  function said(text: string) {
    wanted = text;
    return new Promise<void>((done) => {
      heardIt = done;
    });
  }
  return { heard, kept, pcs, said };
}

function linesOf(events: readonly LinkEvent[] | null): readonly Line[] {
  return (events ?? []).flatMap((event) =>
    event.kind === "line" ? [event.line] : [],
  );
}

const vault = memoryVault();
const files = memoryDrawer();

test(
  "a phone joins the PC by code, keeps it, and talks to it through the Rust link",
  async () => {
    const pairing = rustPairing(CALLS, vault, files, "Phone");
    expect(await pairing.kept()).toEqual([]);
    const joined = await pairing.join(code);
    if (joined.kind !== "joined") {
      throw new Error(`the phone did not join: ${joined.why}`);
    }
    await pairing.keep([joined.pc]);
    const opened = await pairing.open(joined.pc);
    if (opened.kind !== "opened") {
      throw new Error(`the line did not open: ${opened.kind}`);
    }
    const link = opened.link;
    const { heard, said } = listened(link);

    const first = said("re: hello from bun");
    link.say("hello from bun", null, [], "m1");
    await first;
    const answer = heard[1];
    if (answer === undefined) {
      throw new Error("the PC did not answer");
    }
    const second = said("re: and again");
    link.say("and again", quoteOf(answer), [], "m2");
    await second;

    expect(heard.map((one) => [one.speaker, one.text])).toEqual([
      ["owner", "hello from bun"],
      ["assistant", "re: hello from bun"],
      ["owner", "and again"],
      ["assistant", "re: and again"],
    ]);
    expect(answer.at).toBeGreaterThan(0);
    expect(heard[2]?.quote).toEqual({
      by: "assistant",
      text: "re: hello from bun",
      at: answer.at,
    });
    expect(linesOf(pairing.recall())).toEqual(heard);
    const again = rustPairing(CALLS, vault, files, "Phone");
    await again.kept();
    expect(linesOf(again.recall())).toEqual(heard);
    link.close();
    expect(link.say("after closing", null, [], "m3")).toBe(false);
  },
  WAIT_MS,
);

test(
  "the same phone opens its kept PC again without a code",
  async () => {
    const pairing = rustPairing(CALLS, vault, files, "Phone");
    const [kept] = await pairing.kept();
    if (kept === undefined) {
      throw new Error("the PC was not kept");
    }
    const opened = await pairing.open({
      ...kept,
      addresses: ["127.0.0.1:9", ...kept.addresses],
    });
    if (opened.kind !== "opened") {
      throw new Error(`the kept PC did not open: ${opened.kind}`);
    }
    expect([opened.address]).toEqual([...kept.addresses]);
    const link = opened.link;
    const { heard, kept: paths, pcs, said } = listened(link);
    const answered = said("re: back again");
    link.say("back again", null, [], "m4");
    await answered;
    expect(heard.map((one) => one.text)).toEqual([
      "hello from bun",
      "re: hello from bun",
      "and again",
      "re: and again",
      "back again",
      "re: back again",
    ]);
    expect(pcs.map((one) => one.key)).toEqual([kept.key]);
    const photo = said("re: a photo");
    link.say(
      "a photo",
      null,
      [{ id: "1:Dot One.PNG", name: "Dot One.PNG", data: DOT }],
      "m5",
    );
    await photo;
    const sent = heard.at(-2)?.files ?? [];
    expect(sent.map((file) => file.name)).not.toEqual(["Dot One.PNG"]);
    expect(paths).toEqual([{ id: "1:Dot One.PNG", path: sent[0]?.id ?? "" }]);
    link.close();
  },
  WAIT_MS,
);

test(
  "a phone the PC never met is not let in, and a bad code is named",
  async () => {
    const stranger = rustPairing(CALLS, memoryVault(), memoryDrawer(), "Other");
    const [kept] = await rustPairing(CALLS, vault, files, "Phone").kept();
    if (kept === undefined) {
      throw new Error("the PC was not kept");
    }
    expect(await stranger.open(kept)).toEqual({
      kind: "failed",
      why: "refused",
    });
    expect(await stranger.join("not a code")).toEqual({
      kind: "failed",
      why: "unreadable",
    });
  },
  WAIT_MS,
);

test("the web build's sample reply has the blocks Rust reads from it", () => {
  expect(blocksOf(blocks(SAMPLE_TEXT))).toEqual([...SAMPLE_BLOCKS]);
  expect(blocksOf(blocks(SAMPLE_CODE_TEXT))).toEqual([...SAMPLE_CODE_BLOCKS]);
  expect(blocksOf(blocks(SAMPLE_LINK_TEXT))).toEqual([...SAMPLE_LINK_BLOCKS]);
  const typing = `**봐** ${SAMPLE_LINK_PAGE}\n끝`;
  expect(blocksOf(typed(typing))).toEqual(sampleTyped(typing));
});

test("a notice another implementation sealed opens through the phone's Rust", () => {
  const sealed =
    "ZGVmZ2hpamtsbW5vTzPPq/+HTHCJu2UTi6v0sQSv5lj6ctGPLbByX3ySJ1Vmm57CzVUuCr3V6AZqFwRVePu28ZT32n7OnwYMiFrMafj8tURzK+iEffKAIUD9bnc9bhxqhgqHHqv3vilWDq8=";
  expect(openedPreview(openNotice(FAKE_SEAL, sealed))).toEqual({
    tag: "reply",
    title: "도토리",
    body: "내일 9시에 회의가 있어요",
  });
  expect(openNotice(newSeal(), sealed)).toBeUndefined();
});

test("each new seal is a fresh 32-byte key", () => {
  const seal = newSeal();
  expect(atob(seal)).toHaveLength(32);
  expect(newSeal()).not.toBe(seal);
});
