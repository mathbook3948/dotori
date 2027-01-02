import { expect, test } from "bun:test";

import { plainBlocks } from "./blocks";
import type { LinkEvent } from "./link";
import {
  failureOf,
  heardEvent,
  heardLine,
  decideLine,
  fillLine,
  GLANCE,
  findLine,
  pastLine,
  NEXT_FRAME,
  removeRoutineLine,
  ROUTINES,
  changeSkillLine,
  removeSkillLine,
  memoryLine,
  factLine,
  forgetFactLine,
  setSettingLine,
  settingsLine,
  leaveGroupLine,
  splitAliasLine,
  splitFactLine,
  splitGroupNameLine,
  usageLine,
  skillLine,
  SKILLS,
  turnRoutineLine,
  screenLine,
  WATCH_SCREEN,
  RETRY,
  addTopicLine,
  openTopicLine,
  arrangeTopicsLine,
  instructTopicLine,
  removeTopicLine,
  retryLine,
  readFileLine,
  stopJobLine,
  rustLink,
  rustPairing,
  sayLine,
  watchedLine,
  VAULT,
  changeSecretLine,
  forgetSecretLine,
  changeSiteLine,
  unlinkSiteLine,
  CONNECTORS,
  addConnectorLine,
  changeConnectorLine,
  connectorLoginLine,
  removeConnectorLine,
  setScriptConnectorAskLine,
  removeScriptConnectorLine,
  type RustCalls,
  recalledFrom,
} from "./rust";
import { memoryDrawer } from "./shelf";
import { DEVICE, memoryVault, PC, SHELF, type Vault } from "./vault";

const read = plainBlocks;

test("the owner's words and the assistant's replies become lines", () => {
  expect(
    heardLine('{"kind":"owner","text":"hi","files":[],"at":1}', "1", read),
  ).toEqual({
    id: "1",
    speaker: "owner",
    origin: null,
    text: "hi",
    files: [],
    blocks: plainBlocks("hi"),
    at: 1,
    quote: null,
  });
  expect(
    heardLine('{"kind":"reply","text":"hello","files":[]}', "2", read),
  ).toEqual({
    id: "2",
    speaker: "assistant",
    origin: null,
    text: "hello",
    files: [],
    blocks: plainBlocks("hello"),
    at: 0,
    quote: null,
  });
});

test("a line's words are read once, when the line is first drawn", () => {
  const asked: string[] = [];
  const line = heardLine(
    '{"kind":"reply","text":"hello","files":[]}',
    "1",
    (text) => {
      asked.push(text);
      return plainBlocks(text);
    },
  );
  expect(asked).toEqual([]);
  expect(line?.blocks).toEqual(plainBlocks("hello"));
  expect(line?.blocks).toBe(line?.blocks);
  expect(asked).toEqual(["hello"]);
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
    origin: null,
    text: "yes",
    files: [],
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
  expect(JSON.parse(sayLine("hi", null, [], "m1"))).toEqual({
    kind: "say",
    text: "hi",
    id: "m1",
  });
  expect(heardEvent('{"kind":"taken","id":"m1"}', "1", read)).toEqual({
    kind: "taken",
    id: "m1",
  });
  expect(
    JSON.parse(sayLine("yes", { by: "assistant", text: "ready?", at: 4 })),
  ).toEqual({
    kind: "say",
    text: "yes",
    quote: { by: "dotori", text: "ready?", at: 4 },
  });
  const saidIn = { channel: "slack", place: "C1" };
  expect(
    JSON.parse(sayLine("yes", { by: "assistant", text: "hi", at: 4, saidIn })),
  ).toEqual({
    kind: "say",
    text: "yes",
    quote: { by: "dotori", text: "hi", at: 4, said_in: saidIn },
  });
});

test("the PC starting over reads as again, its catching up as live, and other window news is passed", () => {
  expect(heardEvent('{"kind":"again"}', "1", read)).toEqual({ kind: "again" });
  expect(heardEvent('{"kind":"live"}', "1", read)).toEqual({
    kind: "live",
    at: null,
  });
  expect(heardEvent('{"kind":"live","at":1700}', "1", read)).toEqual({
    kind: "live",
    at: 1700,
  });
  expect(
    heardEvent('{"kind":"reply","text":"hi","files":[]}', "3", read),
  ).toEqual({
    kind: "line",
    line: {
      id: "3",
      speaker: "assistant",
      origin: null,
      text: "hi",
      files: [],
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
      address: () => "10.0.0.2:7000",
    },
    read,
  );
  await Bun.sleep(5);
  const heard: LinkEvent[] = [];
  link.open((event) => heard.push(event));
  await Bun.sleep(5);
  expect(heard.map((event) => event.kind)).toEqual(["line", "closed"]);
});

test("a line keeps its id when the PC sends its record again over the same link", async () => {
  const waiting = [
    '{"kind":"reply","text":"one","files":[]}',
    '{"kind":"reply","text":"two","files":[]}',
    '{"kind":"again"}',
    '{"kind":"reply","text":"one","files":[]}',
    '{"kind":"reply","text":"two","files":[]}',
    '{"kind":"reply","text":"three","files":[]}',
  ];
  const link = rustLink(
    {
      say: () => true,
      next: () => Promise.resolve(waiting.shift()),
      close: () => {},
      address: () => "10.0.0.2:7000",
    },
    read,
  );
  const heard: LinkEvent[] = [];
  link.open((event) => heard.push(event));
  await Bun.sleep(5);
  expect(
    heard.flatMap((event) => (event.kind === "line" ? [event.line.id] : [])),
  ).toEqual([
    "0-assistant",
    "0-assistant-2",
    "0-assistant",
    "0-assistant-2",
    "0-assistant-3",
  ]);
});

const PAIR = `${"1".repeat(64)}:${"2".repeat(64)}`;

function stubCalls(fail: unknown = null) {
  let made = 0;
  let sealed = 0;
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
            address: () => "10.0.0.2:7000",
          })
        : Promise.reject(fail),
    blocks: () => "[]",
    typed: () => "[]",
    newSeal() {
      sealed += 1;
      return `${String(sealed).repeat(43)}=`;
    },
    sealWords: (seal, place, words) =>
      `${seal}${place}${btoa(encodeURIComponent(words))}`,
    openWords: (seal, place, sealed) =>
      sealed.startsWith(`${seal}${place}`)
        ? decodeURIComponent(atob(sealed.slice(seal.length + place.length)))
        : undefined,
  };
  return { calls, made: () => made, sealed: () => sealed };
}

test("each join makes a new key, and the phone opens with the one it joined with", async () => {
  const stub = stubCalls();
  const vault = memoryVault();
  const pairing = rustPairing(stub.calls, vault, memoryDrawer(), "Phone");
  const joined = await pairing.join("dotori://x#y");
  expect(joined).toEqual({
    kind: "joined",
    pc: { key: "pc-of-phone-1", name: "Desk", addresses: ["10.0.0.2:7000"] },
  });
  expect(JSON.parse((await vault.read(DEVICE)) ?? "{}").device).toBe("phone-1");
  expect(
    (await pairing.open({ key: "k", name: "Desk", addresses: ["a"] })).kind,
  ).toBe("opened");
  expect(stub.made()).toBe(1);

  const again = await rustPairing(
    stub.calls,
    vault,
    memoryDrawer(),
    "Phone",
  ).join("c");
  expect(again.kind === "joined" && again.pc.key).toBe("pc-of-phone-2");
  expect(JSON.parse((await vault.read(DEVICE)) ?? "{}").device).toBe("phone-2");
});

test("a join that fails keeps the key the phone had", async () => {
  const vault = memoryVault();
  await rustPairing(stubCalls().calls, vault, memoryDrawer(), "Phone").join(
    "c",
  );
  const kept = await vault.read(DEVICE);
  const refusing = stubCalls({ tag: "Refused" }).calls;
  await rustPairing(
    {
      ...refusing,
      newDevice: (name) => ({ key: PAIR, device: "phone-other", name }),
    },
    vault,
    memoryDrawer(),
    "Phone",
  ).join("c");
  expect(await vault.read(DEVICE)).toBe(kept);
});

test("join failures are named by the link's error tag", async () => {
  for (const [tag, why] of [
    ["Unreadable", "unreadable"],
    ["OtherVersion", "other-version"],
    ["Refused", "refused"],
    ["Failed", "failed"],
  ] as const) {
    const pairing = rustPairing(
      stubCalls({ tag }).calls,
      memoryVault(),
      memoryDrawer(),
      "P",
    );
    expect(await pairing.join("c")).toEqual({ kind: "failed", why });
  }
  expect(failureOf(new Error("x"))).toBe("failed");
});

test("the kept PC lives in the vault", async () => {
  const vault = memoryVault();
  const pairing = rustPairing(
    stubCalls().calls,
    vault,
    memoryDrawer(),
    "Phone",
  );
  expect(await pairing.kept()).toEqual([]);
  await pairing.join("c");
  const pc = { key: "a".repeat(64), name: "Desk", addresses: ["a"] };
  await pairing.keep([pc]);
  expect(
    await rustPairing(stubCalls().calls, vault, memoryDrawer(), "Phone").kept(),
  ).toEqual([pc]);
});

test("a PC that cannot be opened says why", async () => {
  const pairing = rustPairing(
    stubCalls({ tag: "OtherVersion" }).calls,
    memoryVault(),
    memoryDrawer(),
    "Phone",
  );
  expect(
    await pairing.open({ key: "k", name: "Desk", addresses: ["a"] }),
  ).toEqual({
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
  const pairing = rustPairing(
    stubCalls().calls,
    vault,
    memoryDrawer(),
    "Phone",
  );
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
  const pairing = rustPairing(stub.calls, vault, memoryDrawer(), "Phone");
  expect(await pairing.kept()).toEqual([]);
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

const ASKED = JSON.stringify({
  kind: "ask",
  id: 7,
  tool: "mail__send",
  input: '{"to":"mina@example.com"}',
  at: 5,
  face: {
    title: "이 작업을 실행할까요?",
    settled: "작업 실행",
    rows: [
      { label: "도구", value: "mail send", part: "tool" },
      {
        label: "받는 사람",
        value: "mina@example.com",
        code: true,
        part: "from a later version",
      },
    ],
    cut: false,
    answerable: true,
    pc: "work",
  },
});

test("a call that waits for the owner reads as the card the PC worded", () => {
  expect(heardEvent(ASKED, "1", read)).toEqual({
    kind: "ask",
    ask: {
      id: 7,
      title: "이 작업을 실행할까요?",
      settled: "작업 실행",
      rows: [
        {
          id: "0:도구",
          label: "도구",
          value: "mail send",
          code: false,
          part: "tool",
        },
        {
          id: "1:받는 사람",
          label: "받는 사람",
          value: "mina@example.com",
          code: true,
        },
      ],
      cut: false,
      answerable: true,
      pc: "work",
      at: 5,
    },
  });
});

test("a card from an older PC keeps the title it asked with and names no PC", () => {
  expect(
    heardEvent(
      '{"kind":"ask","id":7,"face":{"title":"asks","rows":[]}}',
      "1",
      read,
    ),
  ).toMatchObject({ ask: { title: "asks", settled: "asks", pc: null } });
});

test("a card the PC did not word, or worded wrong, is passed over", () => {
  expect(
    heardEvent('{"kind":"ask","id":7,"tool":"t","input":"{}"}', "1", read),
  ).toBeNull();
  expect(
    heardEvent(
      '{"kind":"ask","id":7,"face":{"title":"t","rows":[{"label":1}]}}',
      "1",
      read,
    ),
  ).toBeNull();
  expect(
    heardEvent('{"kind":"decided","id":"7","ok":true}', "1", read),
  ).toBeNull();
});

test("what became of a card reads by its id", () => {
  expect(heardEvent('{"kind":"decided","id":7,"ok":true}', "1", read)).toEqual({
    kind: "decided",
    id: 7,
    ok: true,
  });
  expect(heardEvent('{"kind":"decided","id":7,"ok":false}', "1", read)).toEqual(
    {
      kind: "decided",
      id: 7,
      ok: false,
    },
  );
  expect(heardEvent('{"kind":"lapsed","id":7}', "1", read)).toEqual({
    kind: "lapsed",
    id: 7,
  });
  expect(heardEvent('{"kind":"ran","id":7,"text":"sent"}', "1", read)).toEqual({
    kind: "ran",
    id: 7,
    came: null,
  });
});

test("what came of an allowed call reads as the PC words the card's foot", () => {
  const ran = (face: object) =>
    heardEvent(
      JSON.stringify({ kind: "ran", id: 7, text: "t", face }),
      "1",
      read,
    );
  expect(
    ran({
      note: { text: "오류", tone: "danger" },
      body: "",
      outputs: [{ label: "결과", text: "dotori" }],
    }),
  ).toEqual({
    kind: "ran",
    id: 7,
    came: {
      note: { text: "오류", tone: "danger" },
      said: "",
      body: [],
      outputs: [{ id: "0:결과", label: "결과", text: "dotori" }],
    },
  });
  expect(ran({ body: "보냈어요" })).toMatchObject({
    came: { note: null, said: "보냈어요", body: read("보냈어요"), outputs: [] },
  });
  expect(ran({ note: { text: "x", tone: "loud" }, body: " " })).toEqual({
    kind: "ran",
    id: 7,
    came: null,
  });
});

test("deciding names the card the way the PC reads it", () => {
  expect(JSON.parse(decideLine(7, true))).toEqual({
    kind: "decide",
    id: 7,
    ok: true,
  });
});

test("a model that could not answer reads with why, and trying again is one line", () => {
  expect(
    heardEvent(
      '{"kind":"model_failed","failure":"busy","detail":"529","at":3}',
      "1",
      read,
    ),
  ).toEqual({ kind: "failed", failure: "busy", detail: "529", at: 3 });
  expect(
    heardEvent(
      '{"kind":"model_failed","failure":"other","cause":"no_agent"}',
      "1",
      read,
    ),
  ).toEqual({ kind: "failed", failure: "no_agent", detail: "" });
  expect(
    heardEvent('{"kind":"model_failed","failure":"new"}', "1", read),
  ).toEqual({ kind: "failed", failure: "other", detail: "" });
  expect(heardEvent('{"kind":"retried"}', "1", read)).toEqual({
    kind: "retried",
  });
  expect(JSON.parse(RETRY)).toEqual({ kind: "retry" });
});

test("files sent with a line are named without the PC's folders", () => {
  const heard = heardLine(
    JSON.stringify({
      kind: "owner",
      text: "",
      files: ["/home/me/work/attachments/dot.png", "C:\\Users\\me\\a.pdf", 3],
    }),
    "1",
    read,
  );
  expect(heard?.files).toEqual([
    { id: "/home/me/work/attachments/dot.png", name: "dot.png" },
    { id: "C:\\Users\\me\\a.pdf", name: "a.pdf" },
  ]);
});

test("files the phone carries ride on the line it says", () => {
  expect(
    JSON.parse(
      sayLine("look", null, [{ id: "1:a.png", name: "a.png", data: "aGk=" }]),
    ),
  ).toEqual({
    kind: "say",
    text: "look",
    carried: [{ id: "1:a.png", name: "a.png", data: "aGk=" }],
  });
});

test("a card that asks the owner to type reads as the PC worded it", () => {
  const heard = heardEvent(
    JSON.stringify({
      kind: "form",
      id: 4,
      form: { form: "secret" },
      at: 1,
      face: {
        title: "shop 아이디와 비밀번호를 맡겨 주세요",
        lines: ["shop.example.com에 보낼 때만 써요"],
        fields: [
          { name: "id", label: "아이디", hidden: false },
          { name: "password", label: "비밀번호", hidden: true },
        ],
        keep: "저장",
        later: "나중에",
        on_pc: false,
      },
    }),
    "1",
    read,
  );
  expect(heard).toEqual({
    kind: "form",
    form: {
      id: 4,
      title: "shop 아이디와 비밀번호를 맡겨 주세요",
      lines: ["shop.example.com에 보낼 때만 써요"],
      fields: [
        { id: "id", label: "아이디", hidden: false },
        { id: "password", label: "비밀번호", hidden: true },
      ],
      keep: "저장",
      later: "나중에",
      onPc: false,
    },
  });
  expect(heardEvent('{"kind":"form","id":4,"form":{}}', "1", read)).toBeNull();
  expect(
    heardEvent(
      '{"kind":"form_closed","id":4,"closed":{"closed":"kept"},"said":"맡겼어요"}',
      "1",
      read,
    ),
  ).toEqual({ kind: "formClosed", id: 4, said: "맡겼어요" });
});

test("what the owner typed goes back by field, and putting off sends nothing", () => {
  expect(JSON.parse(fillLine(4, { id: "me", password: "pw" }))).toEqual({
    kind: "fill",
    id: 4,
    values: { id: "me", password: "pw" },
  });
  expect(JSON.parse(fillLine(4, null))).toEqual({
    kind: "fill",
    id: 4,
    values: null,
  });
});

test("lines from other chat apps and routines read as the PC window shows them", () => {
  expect(
    heardEvent(
      '{"kind":"traffic","channel":"slack","place":"C1","who":"Sora","text":"hi","at":5}',
      "1",
      read,
    ),
  ).toEqual({
    kind: "line",
    line: {
      id: "1",
      speaker: "owner",
      origin: { channel: "slack", place: "C1", alsoTo: null },
      text: "hi",
      files: [],
      blocks: read("hi"),
      at: 5,
      quote: null,
    },
  });
  const routine = heardEvent(
    JSON.stringify({
      kind: "traffic",
      channel: "routine",
      place: "아침 브리핑",
      who: "dotori",
      text: "<routine_delivery>telegram</routine_delivery>\n맑아요",
      at: 6,
    }),
    "1",
    read,
  );
  expect(routine?.kind === "line" ? routine.line : null).toMatchObject({
    speaker: "assistant",
    origin: { channel: "routine", place: "아침 브리핑", alsoTo: "telegram" },
    text: "맑아요",
  });
  const chatOnly = heardEvent(
    JSON.stringify({
      kind: "traffic",
      channel: "routine",
      place: "r",
      who: "dotori",
      text: "<routine_delivery>chat</routine_delivery>\n맑아요",
      at: 6,
    }),
    "1",
    read,
  );
  expect(
    chatOnly?.kind === "line" ? chatOnly.line.origin?.alsoTo : "x",
  ).toBeNull();
  expect(
    heardEvent(
      '{"kind":"traffic","channel":"decision","place":"t","who":"Sora","text":"ok","at":1}',
      "1",
      read,
    ),
  ).toEqual({ kind: "turn" });
  expect(
    heardEvent(
      '{"kind":"traffic","channel":"routine","place":"r","who":"Sora","text":"go","at":1}',
      "1",
      read,
    ),
  ).toEqual({ kind: "turn" });
  expect(
    heardEvent(
      '{"kind":"traffic","channel":"topic","place":"reply:dev-1","who":"topic:개발","text":"고쳤어요","at":1}',
      "1",
      read,
    ),
  ).toEqual({ kind: "turn" });
  const topicReq = heardEvent(
    '{"kind":"traffic","channel":"topic","place":"req:default:dev-1:1","who":"topic:도토리","text":"버그 고쳐줘","at":2}',
    "2",
    read,
  );
  expect(topicReq?.kind === "line" ? topicReq.line.speaker : null).toBe(
    "owner",
  );
  expect(topicReq?.kind === "line" ? topicReq.line.origin : null).toEqual({
    channel: "topic",
    place: "req:default:dev-1:1",
    alsoTo: null,
    label: "도토리",
  });
  const topicReply = heardEvent(
    '{"kind":"traffic","channel":"topic","place":"reply:dev-1","who":"dotori","text":"개발 쪽에서 고쳤대요","at":3}',
    "3",
    read,
  );
  expect(topicReply?.kind === "line" ? topicReply.line.speaker : null).toBe(
    "assistant",
  );
  expect(topicReply?.kind === "line" ? topicReply.line.origin : null).toEqual({
    channel: "topic",
    place: "reply:dev-1",
    alsoTo: null,
  });
});

test("a room's name reads with its server and thread", () => {
  expect(
    heardEvent(
      JSON.stringify({
        kind: "named",
        channel: "discord",
        place: "C9",
        room: {
          kind: "shared",
          group: "Friends",
          name: "#general",
          thread: { kind: "titled", title: "Trip" },
        },
      }),
      "1",
      read,
    ),
  ).toEqual({
    kind: "named",
    channel: "discord",
    place: "C9",
    room: {
      kind: "shared",
      group: "Friends",
      name: "#general",
      thread: { kind: "titled", title: "Trip" },
    },
  });
  expect(
    heardEvent(
      '{"kind":"named","channel":"slack","place":"D1","room":{"kind":"direct"}}',
      "1",
      read,
    ),
  ).toEqual({
    kind: "named",
    channel: "slack",
    place: "D1",
    room: { kind: "direct" },
  });
  expect(
    heardEvent(
      '{"kind":"named","channel":"slack","place":"D1","room":null}',
      "1",
      read,
    ),
  ).toEqual({ kind: "named", channel: "slack", place: "D1", room: null });
});

test("the browser's screen reads through the line, and watching it is a line too", () => {
  expect(
    heardEvent(
      JSON.stringify({
        kind: "screen",
        line: '{"kind":"state","mode":"owner"}',
      }),
      "1",
      read,
    ),
  ).toEqual({
    kind: "screen",
    said: {
      kind: "state",
      state: {
        mode: "owner",
        url: null,
        asked: null,
        login: null,
        card: null,
        picker: null,
      },
    },
  });
  expect(heardEvent('{"kind":"screen","line":"nope"}', "1", read)).toBeNull();
  expect(heardEvent('{"kind":"screen_down"}', "1", read)).toEqual({
    kind: "screenDown",
  });
  expect(JSON.parse(WATCH_SCREEN)).toEqual({ kind: "watch_screen" });
  expect(JSON.parse(NEXT_FRAME)).toEqual({ kind: "next_frame" });
  expect(JSON.parse(screenLine('{"kind":"give"}'))).toEqual({
    kind: "to_screen",
    line: '{"kind":"give"}',
  });
});

test("the routines lines read as the PC expects", () => {
  expect(JSON.parse(ROUTINES)).toEqual({ kind: "routines" });
  expect(JSON.parse(turnRoutineLine("a", false))).toEqual({
    kind: "turn_routine",
    id: "a",
    on: false,
  });
  expect(JSON.parse(removeRoutineLine("a"))).toEqual({
    kind: "remove_routine",
    id: "a",
  });
});

test("the drawer's lists read as the PC words them, and a PC without them reads as empty", () => {
  expect(JSON.parse(GLANCE)).toEqual({ kind: "glance" });
  const glanced = {
    kind: "glanced",
    glance: {
      coming: [
        { id: "brief", title: "아침 브리핑", under: "내일 오전 8:00" },
        { title: "no id" },
      ],
      learned: [{ id: "f1", title: "고양이 이름은 호두", under: "오늘" }],
      changed: [{ id: "receipts", title: "receipts" }],
    },
  };
  expect(heardEvent(JSON.stringify(glanced), "1", read)).toEqual({
    kind: "glance",
    glance: {
      coming: [{ id: "brief", title: "아침 브리핑", under: "내일 오전 8:00" }],
      learned: [{ id: "f1", title: "고양이 이름은 호두", under: "오늘" }],
      changed: [{ id: "receipts", title: "receipts", under: null }],
    },
  });
  const older = {
    kind: "glanced",
    glance: { routines: [], facts: [], skills: ["receipts"] },
  };
  expect(heardEvent(JSON.stringify(older), "1", read)).toEqual({
    kind: "glance",
    glance: { coming: [], learned: [], changed: [] },
  });
});

test("a search and the conversation around a found line read as the PC sends them", () => {
  expect(JSON.parse(findLine("tea", null))).toEqual({
    kind: "find",
    query: "tea",
  });
  expect(JSON.parse(findLine("tea", "r3"))).toEqual({
    kind: "find",
    query: "tea",
    before: "r3",
  });
  expect(JSON.parse(pastLine("r3", "before"))).toEqual({
    kind: "past",
    id: "r3",
    toward: "before",
  });
  const found = {
    kind: "found",
    query: "tea",
    found: {
      hits: [
        {
          id: "r3",
          nth: 1,
          who: "나",
          text: "보리차 마시자",
          marks: [{ from: 2, to: 3 }],
          day: "어제",
        },
        { who: "no id" },
      ],
      next: "r3",
      none: "일치하는 대화가 없어요",
    },
  };
  expect(heardEvent(JSON.stringify(found), "1", read)).toEqual({
    kind: "found",
    query: "tea",
    before: null,
    found: {
      hits: [
        {
          id: "r3:1",
          record: "r3",
          nth: 1,
          who: "나",
          text: "보리차 마시자",
          marks: [{ from: 2, to: 3 }],
          day: "어제",
        },
      ],
      next: "r3",
      none: "일치하는 대화가 없어요",
      failed: null,
    },
  });
  const shown = {
    kind: "past_shown",
    id: "r3",
    toward: "around",
    run: {
      lines: [
        {
          id: "r2",
          nth: 0,
          line: { kind: "owner", text: "차 뭐 있지", at: 5 },
        },
        { id: "r3", nth: 1, line: { kind: "working", busy: true } },
        { id: "r3", nth: 2, line: { kind: "reply", text: "보리차요", at: 6 } },
      ],
      older: "r2",
    },
  };
  const heard = heardEvent(JSON.stringify(shown), "1", read);
  expect(heard?.kind).toBe("past");
  if (heard?.kind === "past") {
    expect(heard.id).toBe("r3");
    expect(heard.toward).toBe("around");
    expect(
      heard.run.lines.map((said) => [said.line.id, said.line.text]),
    ).toEqual([
      ["r2:0", "차 뭐 있지"],
      ["r3:2", "보리차요"],
    ]);
    expect([heard.run.older, heard.run.newer, heard.run.failed]).toEqual([
      "r2",
      null,
      null,
    ]);
  }
});

test("the routines page reads as the PC words it", () => {
  const listed = {
    kind: "routines_listed",
    list: {
      routines: [
        {
          id: "brief",
          name: "아침 브리핑",
          about: "오늘 일정을 알려 줘요",
          under: "매일 오전 8:00, Telegram에도 보내요",
          next: "내일 오전 8:00",
          on: true,
          app: "telegram",
        },
        { name: "no id" },
        { id: "off", name: "B", under: "u", on: false },
      ],
      broken: [{ title: "x.js를 읽지 못했어요", hint: "고쳐 주세요" }],
      empty: { title: "아직 루틴이 없어요", hint: "부탁해 보세요" },
    },
  };
  expect(heardEvent(JSON.stringify(listed), "1", read)).toEqual({
    kind: "routines",
    list: {
      about: "",
      routines: [
        {
          id: "brief",
          name: "아침 브리핑",
          about: "오늘 일정을 알려 줘요",
          under: "매일 오전 8:00, Telegram에도 보내요",
          next: "내일 오전 8:00",
          on: true,
          failed: null,
          app: "telegram",
        },
        {
          id: "off",
          name: "B",
          about: "",
          under: "u",
          next: null,
          on: false,
          failed: null,
          app: null,
        },
      ],
      broken: [{ id: "0", title: "x.js를 읽지 못했어요", hint: "고쳐 주세요" }],
      empty: {
        id: "empty",
        title: "아직 루틴이 없어요",
        hint: "부탁해 보세요",
      },
      failed: null,
    },
  });
});

test("site icons read as the PC keeps them, and a picture that is no base64 is none", () => {
  const said = {
    kind: "site_icons",
    icons: [
      { site: "a.example.com", picture: "aWNvbg==" },
      { site: "b.example.com", reading: true },
      { site: "c.example.com" },
      { site: "d.example.com", picture: 'x" onerror="' },
      { picture: "aWNvbg==" },
    ],
  };
  expect(heardEvent(JSON.stringify(said), "1", read)).toEqual({
    kind: "siteIcons",
    icons: [
      { site: "a.example.com", picture: "aWNvbg==", reading: false },
      { site: "b.example.com", picture: null, reading: true },
      { site: "c.example.com", picture: null, reading: false },
      { site: "d.example.com", picture: null, reading: false },
    ],
  });
});

test("the skills page and an opened skill read as the PC words them", () => {
  const listed = {
    kind: "skills_listed",
    list: {
      skills: [
        {
          name: "shop-receipts",
          summary: "s",
          files: 2,
          site: "shop.example.com",
        },
        { summary: "no name" },
      ],
      empty: { title: "t", hint: "h" },
      failed: "f",
    },
  };
  expect(heardEvent(JSON.stringify(listed), "1", read)).toEqual({
    kind: "skills",
    list: {
      about: "",
      skills: [
        {
          id: "shop-receipts",
          name: "shop-receipts",
          summary: "s",
          files: 2,
          site: "shop.example.com",
        },
      ],
      broken: [],
      empty: { id: "empty", title: "t", hint: "h" },
      failed: "f",
    },
  });
  const shown = {
    kind: "skill_shown",
    name: "shop-receipts",
    skill: {
      name: "shop-receipts",
      description: "d",
      body: "steps",
      base: "seen",
      files: [
        { path: "a.md", text: "A" },
        { path: "b.md", text: "B" },
      ],
    },
  };
  expect(heardEvent(JSON.stringify(shown), "1", read)).toEqual({
    kind: "skill",
    name: "shop-receipts",
    skill: {
      name: "shop-receipts",
      description: "d",
      site: null,
      body: read("steps"),
      text: "steps",
      base: "seen",
      files: [
        { id: "0:a.md", path: "a.md", text: "A", last: false },
        { id: "1:b.md", path: "b.md", text: "B", last: true },
      ],
    },
    changed: false,
    refused: null,
  });
  const refused = { ...shown, changed: false, refused: "changed elsewhere" };
  expect(heardEvent(JSON.stringify(refused), "1", read)).toMatchObject({
    changed: false,
    refused: "changed elsewhere",
  });
  expect(
    heardEvent(JSON.stringify({ ...shown, changed: true }), "1", read),
  ).toMatchObject({ changed: true, refused: null });
  expect(heardEvent('{"kind":"skill_shown","name":"gone"}', "1", read)).toEqual(
    {
      kind: "skill",
      name: "gone",
      skill: null,
      changed: false,
      refused: null,
    },
  );
  expect(JSON.parse(SKILLS)).toEqual({ kind: "skills" });
  expect(JSON.parse(skillLine("a"))).toEqual({ kind: "skill", name: "a" });
  expect(JSON.parse(changeSkillLine("a", "seen", "new"))).toEqual({
    kind: "change_skill",
    name: "a",
    base: "seen",
    body: "new",
  });
  expect(JSON.parse(removeSkillLine("a", "seen"))).toEqual({
    kind: "remove_skill",
    name: "a",
    base: "seen",
  });
});

test("the vault page reads as the PC words it and vault changes encode cleanly", () => {
  const listed = {
    kind: "vault_listed",
    list: {
      about: "Encrypted",
      items: [
        {
          kind: "secret",
          id: "secret:bank",
          name: "bank",
          hosts: ["api.bank.example.com", 42],
          username: "me@bank.example.com",
          takes_id: true,
          label: "Token",
          detail: "Sent only to these hosts",
        },
        {
          kind: "site",
          id: "site:https://github.com#1",
          site: "GitHub",
          host: "github.com",
          username: "alice",
          account: "alice",
          detail: "Logs in automatically",
          trusted: true,
          can_trust: true,
        },
        { kind: "unknown", id: "bad" },
      ],
      empty: "Empty",
      no_match: "No matches",
      note: { item: "secret:bank", field: "hosts", text: "Bad hosts" },
    },
  };
  expect(heardEvent(JSON.stringify(listed), "1", read)).toEqual({
    kind: "vault",
    list: {
      about: "Encrypted",
      items: [
        {
          kind: "secret",
          id: "secret:bank",
          name: "bank",
          hosts: ["api.bank.example.com"],
          username: "me@bank.example.com",
          takesId: true,
          label: "Token",
          detail: "Sent only to these hosts",
        },
        {
          kind: "site",
          id: "site:https://github.com#1",
          site: "GitHub",
          host: "github.com",
          username: "alice",
          account: "alice",
          detail: "Logs in automatically",
          trusted: true,
          canTrust: true,
        },
      ],
      empty: "Empty",
      noMatch: "No matches",
      note: { item: "secret:bank", field: "hosts", text: "Bad hosts" },
    },
  });
  expect(JSON.parse(VAULT)).toEqual({ kind: "vault" });
  expect(JSON.parse(changeSecretLine("bank", ["a.com"], null, "tok"))).toEqual({
    kind: "change_secret",
    name: "bank",
    hosts: ["a.com"],
    value: "tok",
  });
  expect(JSON.parse(changeSecretLine("bank", ["a.com"], "me", ""))).toEqual({
    kind: "change_secret",
    name: "bank",
    hosts: ["a.com"],
    id: "me",
    value: "",
  });
  expect(JSON.parse(forgetSecretLine("bank"))).toEqual({
    kind: "forget_secret",
    name: "bank",
  });
  expect(
    JSON.parse(changeSiteLine("site:1", "GitHub", "alice", "pw", true)),
  ).toEqual({
    kind: "change_site",
    name: "site:1",
    site: "GitHub",
    id: "alice",
    password: "pw",
    trusted: true,
  });
  expect(JSON.parse(unlinkSiteLine("site:1"))).toEqual({
    kind: "unlink_site",
    name: "site:1",
  });
});

test("the connectors page reads as the PC words it and connector changes encode cleanly", () => {
  const listed = {
    kind: "connectors_listed",
    list: {
      items: [
        {
          kind: "mcp",
          id: "mcp:notion",
          name: "notion",
          location: "https://mcp.notion.com/mcp",
          by_program: false,
          address: "https://mcp.notion.com/mcp",
          program: "",
          args: "",
          multi_part: false,
          has_token: true,
          asks_token: true,
          token_page: "https://notion.so/tokens",
          client_id: "cid",
          has_client_secret: true,
          has_login: true,
          ask: "auto",
          ask_label: "Automatic",
          icon: "connector:notion",
          status: {
            tone: "warn",
            text: "Sign in to use its tools.",
            needs_login: true,
          },
        },
        {
          kind: "mcp",
          id: "mcp:unsafe",
          name: "unsafe",
          location: "tool --flag",
          by_program: true,
          program: "tool",
          args: "--flag",
          token_page: "javascript:alert(1)",
          ask: "never",
          ask_label: "Nothing",
        },
        {
          kind: "script",
          id: "script:ownwork",
          name: "ownwork",
          description: "Leave requests",
          hosts: "work.example.com",
          ask: "changes",
          ask_label: "Data changes",
          status: {
            tone: "danger",
            text: "Paused",
          },
        },
        {
          kind: "broken",
          id: "broken:old",
          name: "old",
          status: "Couldn't read",
        },
        { kind: "unknown", id: "bad", name: "bad" },
      ],
      presets: [
        {
          id: "zapier",
          title: "Zapier",
          about: "Automations",
          address: "https://mcp.zapier.com/api/mcp/mcp",
          ask: "auto",
          pc_only: false,
          token_page: "https://mcp.zapier.com",
        },
        {
          id: "linear",
          title: "Linear",
          about: "Issues",
          address: "https://mcp.linear.app/mcp",
          ask: "auto",
          pc_only: true,
          token_page: "http://insecure.example.com",
        },
      ],
      mcp_asks: [
        { id: "auto", label: "Automatic" },
        { id: "never", label: "Nothing" },
      ],
      script_asks: [{ id: "changes", label: "Data changes" }],
      empty: "No connectors yet.",
      no_match: "No matches.",
      note: { item: "add", field: "token", text: "Needs token" },
    },
  };
  expect(heardEvent(JSON.stringify(listed), "1", read)).toEqual({
    kind: "connectors",
    list: {
      items: [
        {
          kind: "mcp",
          id: "mcp:notion",
          name: "notion",
          location: "https://mcp.notion.com/mcp",
          byProgram: false,
          address: "https://mcp.notion.com/mcp",
          program: "",
          args: "",
          multiPart: false,
          hasToken: true,
          asksToken: true,
          tokenPage: "https://notion.so/tokens",
          clientId: "cid",
          hasClientSecret: true,
          hasLogin: true,
          ask: "auto",
          askLabel: "Automatic",
          icon: "connector:notion",
          status: {
            tone: "warn",
            text: "Sign in to use its tools.",
            needsLogin: true,
          },
        },
        {
          kind: "mcp",
          id: "mcp:unsafe",
          name: "unsafe",
          location: "tool --flag",
          byProgram: true,
          address: "",
          program: "tool",
          args: "--flag",
          multiPart: false,
          hasToken: false,
          asksToken: false,
          tokenPage: null,
          clientId: "",
          hasClientSecret: false,
          hasLogin: false,
          ask: "never",
          askLabel: "Nothing",
          icon: null,
          status: null,
        },
        {
          kind: "script",
          id: "script:ownwork",
          name: "ownwork",
          description: "Leave requests",
          hosts: "work.example.com",
          ask: "changes",
          askLabel: "Data changes",
          status: {
            tone: "danger",
            text: "Paused",
            needsLogin: false,
          },
        },
        {
          kind: "broken",
          id: "broken:old",
          name: "old",
          status: "Couldn't read",
        },
      ],
      presets: [
        {
          id: "zapier",
          title: "Zapier",
          about: "Automations",
          address: "https://mcp.zapier.com/api/mcp/mcp",
          ask: "auto",
          pcOnly: false,
          tokenPage: "https://mcp.zapier.com",
        },
        {
          id: "linear",
          title: "Linear",
          about: "Issues",
          address: "https://mcp.linear.app/mcp",
          ask: "auto",
          pcOnly: true,
          tokenPage: null,
        },
      ],
      mcpAsks: [
        { id: "auto", label: "Automatic" },
        { id: "never", label: "Nothing" },
      ],
      scriptAsks: [{ id: "changes", label: "Data changes" }],
      empty: "No connectors yet.",
      noMatch: "No matches.",
      note: { item: "add", field: "token", text: "Needs token" },
      login: null,
      late: false,
    },
  });
  expect(JSON.parse(CONNECTORS)).toEqual({ kind: "connectors" });
  expect(
    JSON.parse(
      addConnectorLine({
        preset: "zapier",
        name: "zapier",
        byProgram: false,
        address: "https://mcp.zapier.com/api/mcp/mcp",
        program: "",
        args: "",
        token: "secret",
        clientId: "",
        clientSecret: "",
        ask: "auto",
        signsIn: false,
      }),
    ),
  ).toEqual({
    kind: "add_connector",
    preset: "zapier",
    name: "zapier",
    by_program: false,
    address: "https://mcp.zapier.com/api/mcp/mcp",
    program: "",
    args: "",
    token: "secret",
    ask: "auto",
  });
  expect(
    JSON.parse(
      addConnectorLine({
        preset: null,
        name: "local",
        byProgram: true,
        address: "",
        program: "npx",
        args: "-y tool",
        token: "",
        clientId: "",
        clientSecret: "",
        ask: "every",
        signsIn: false,
      }),
    ),
  ).toEqual({
    kind: "add_connector",
    name: "local",
    by_program: true,
    address: "",
    program: "npx",
    args: "-y tool",
    token: "",
    ask: "every",
  });
  expect(
    JSON.parse(
      changeConnectorLine({
        was: "github",
        name: "github",
        byProgram: false,
        address: "https://api.githubcopilot.com/mcp/",
        program: "",
        args: "",
        token: "tok",
        clientId: "cid",
        clientSecret: "csec",
        ask: "changes",
        signsIn: false,
      }),
    ),
  ).toEqual({
    kind: "change_connector",
    was: "github",
    name: "github",
    by_program: false,
    address: "https://api.githubcopilot.com/mcp/",
    program: "",
    args: "",
    token: "tok",
    client_id: "cid",
    client_secret: "csec",
    ask: "changes",
  });
  expect(JSON.parse(removeConnectorLine("github"))).toEqual({
    kind: "remove_connector",
    name: "github",
  });
  expect(JSON.parse(setScriptConnectorAskLine("ownwork", "every"))).toEqual({
    kind: "set_script_connector_ask",
    name: "ownwork",
    ask: "every",
  });
  expect(JSON.parse(removeScriptConnectorLine("ownwork"))).toEqual({
    kind: "remove_script_connector",
    name: "ownwork",
  });
});

test("the memory page and an opened fact read as the PC words them", () => {
  const listed = {
    kind: "memory_listed",
    list: {
      query: "tea",
      overview: "o",
      facts: [
        { id: "f1", text: "likes tea", learned: "Today", subject: "Mina" },
        {},
      ],
      parts: [
        {
          id: "people",
          name: "People",
          about: "Mina",
          count: 1,
          sections: [
            {
              id: "e1",
              kind: "person",
              name: "Mina",
              names: [{ id: "a1", name: "Minnie" }],
              groups: [{ name: "Family", names: [{ id: "g1", name: "Us" }] }],
              facts: [{ id: "f1", text: "likes tea", learned: "Today" }],
            },
          ],
        },
        { id: "recent", name: "Recent", sections: [] },
      ],
      empty: { title: "t", hint: "" },
    },
  };
  expect(heardEvent(JSON.stringify(listed), "1", read)).toEqual({
    kind: "memory",
    list: {
      query: "tea",
      facts: [
        { id: "f1", text: "likes tea", learned: "Today", subject: "Mina" },
      ],
      parts: [
        {
          id: "people",
          name: "People",
          about: "Mina",
          count: 1,
          sections: [
            {
              id: "e1",
              kind: "person",
              name: "Mina",
              caption: "",
              names: [{ id: "a1", name: "Minnie" }],
              groups: [
                {
                  id: "Family",
                  name: "Family",
                  names: [{ id: "g1", name: "Us" }],
                },
              ],
              members: [],
              facts: [
                { id: "f1", text: "likes tea", learned: "Today", subject: "" },
              ],
            },
          ],
        },
        { id: "recent", name: "Recent", about: "", count: null, sections: [] },
      ],
      empty: { id: "empty", title: "t", hint: "" },
      failed: null,
    },
  });
  const shown = {
    kind: "fact_shown",
    id: "f1",
    fact: {
      id: "f1",
      text: "likes tea",
      learned: "2026-12-19",
      heard: [
        {
          id: "r1",
          text: "I like tea",
          channel: "telegram",
          at: "2026-12-19 09:00",
        },
      ],
      around: [
        {
          id: "f0",
          label: "Replaced",
          text: "likes coffee",
          when: "2026",
          opens: true,
        },
        {
          id: "passed",
          label: "Last day",
          text: "2026-12-20",
          undo: { fact: "f1", label: "Undo" },
        },
      ],
    },
  };
  expect(heardEvent(JSON.stringify(shown), "1", read)).toEqual({
    kind: "fact",
    id: "f1",
    fact: {
      id: "f1",
      text: "likes tea",
      learned: "2026-12-19",
      heard: [
        {
          id: "r1",
          text: "I like tea",
          channel: "telegram",
          at: "2026-12-19 09:00",
        },
      ],
      around: [
        {
          id: "0:f0",
          label: "Replaced",
          text: "likes coffee",
          when: "2026",
          opens: "f0",
          undo: null,
        },
        {
          id: "1:passed",
          label: "Last day",
          text: "2026-12-20",
          when: "",
          opens: null,
          undo: { fact: "f1", label: "Undo" },
        },
      ],
    },
  });
  expect(heardEvent('{"kind":"fact_shown","id":"gone"}', "1", read)).toEqual({
    kind: "fact",
    id: "gone",
    fact: null,
  });
  expect(JSON.parse(memoryLine("tea"))).toEqual({
    kind: "memory",
    query: "tea",
  });
  expect(JSON.parse(factLine("f1"))).toEqual({ kind: "fact", id: "f1" });
  expect(JSON.parse(forgetFactLine("f1"))).toEqual({
    kind: "forget_fact",
    id: "f1",
  });
  expect(JSON.parse(splitAliasLine("a1"))).toEqual({
    kind: "split_alias",
    id: "a1",
  });
  expect(JSON.parse(splitGroupNameLine("g1"))).toEqual({
    kind: "split_group_name",
    id: "g1",
  });
  expect(JSON.parse(leaveGroupLine("e1", "Family"))).toEqual({
    kind: "leave_group",
    entity: "e1",
    group: "Family",
  });
  expect(JSON.parse(splitFactLine("f2"))).toEqual({
    kind: "split_fact",
    id: "f2",
  });
});

test("where the PC kept carried files is heard file by file", () => {
  const kept = {
    kind: "kept",
    files: [
      { id: "3:Sea View.JPG", path: "/work/attachments/Sea_View-2.jpg" },
      { id: 4, path: "/work/attachments/other.jpg" },
      null,
    ],
  };
  expect(heardEvent(JSON.stringify(kept), "1", read)).toEqual({
    kind: "kept",
    files: [{ id: "3:Sea View.JPG", path: "/work/attachments/Sea_View-2.jpg" }],
  });
});

test("the usage page reads as the PC words it", () => {
  const shown = {
    kind: "usage_shown",
    usage: {
      span: "week",
      spans: [
        { span: "today", label: "Today" },
        { span: "nope", label: "?" },
      ],
      total: "1.2K tokens",
      totals: [{ label: "Input", value: "1,200" }],
      bars: [{ name: "Dec 19", count: "1,234", height: 1400 }],
      models: {
        title: "By model",
        rows: [
          {
            name: "a",
            figures: [{ label: "Input", value: "1" }],
            total: "1 tokens",
          },
          { name: "b", figures: [] },
        ],
      },
    },
  };
  expect(heardEvent(JSON.stringify(shown), "1", read)).toEqual({
    kind: "usage",
    usage: {
      span: "week",
      spans: [
        { id: "today", span: "today", label: "Today" },
        { id: "today", span: "today", label: "?" },
      ],
      empty: null,
      total: "1.2K tokens",
      totals: [{ id: "0", label: "Input", value: "1,200" }],
      bars: [{ id: "0", name: "Dec 19", count: "1,234", height: 1000 }],
      models: {
        title: "By model",
        rows: [
          {
            id: "0:a",
            first: true,
            name: "a",
            figures: [{ id: "0", label: "Input", value: "1" }],
            total: "1 tokens",
          },
          { id: "1:b", first: false, name: "b", figures: [], total: "" },
        ],
      },
      works: { title: "", rows: [] },
    },
  });
  expect(JSON.parse(usageLine("month"))).toEqual({
    kind: "usage",
    span: "month",
  });
});

test("the seal is made once and kept until the phone starts over", async () => {
  const stub = stubCalls();
  const vault = memoryVault();
  const pairing = rustPairing(stub.calls, vault, memoryDrawer(), "Phone");
  const first = await pairing.seal();
  expect(await pairing.seal()).toBe(first);
  expect(stub.sealed()).toBe(1);
  await vault.write("seal", "not a seal");
  expect(await pairing.seal()).toBe(`${"2".repeat(43)}=`);
});

test("a settings part reads as the PC words it, and an unknown row only shows", () => {
  const shown = {
    kind: "settings_shown",
    page: {
      part: "general",
      title: "General",
      rows: [
        {
          id: "assistant",
          label: "Name",
          value: { kind: "text", text: "Dotori", longest: 20 },
        },
        {
          id: "language",
          label: "Language",
          under: "Spoken everywhere",
          group: "Voice",
          group_about: "How it talks",
          value: {
            kind: "choice",
            chosen: "en",
            options: [{ id: "en", label: "English", also: "US", usual: true }],
            blank: "Pick one",
            longest: 200,
          },
        },
        { id: "later", label: "Later", value: { kind: "dial", text: "?" } },
        {
          id: "source",
          label: "Source",
          value: { kind: "link", text: "code", url: "https://example.com" },
        },
        {
          id: "odd",
          label: "Odd",
          value: { kind: "link", text: "odd", url: "tel:1" },
        },
        {
          id: "key",
          label: "Key",
          value: { kind: "secret", set: false, blank: "sk-…" },
        },
        {
          id: "built",
          label: "Built in",
          value: { kind: "shown", text: "KURE", about: "For Korean" },
        },
        { id: "more", label: "More", value: { kind: "opens", part: "nope" } },
      ],
      note: "Too long",
      late: true,
    },
  };

  expect(heardEvent(JSON.stringify(shown), "1", read)).toEqual({
    kind: "settings",
    page: {
      part: "general",
      title: "General",
      about: "",
      rows: [
        {
          id: "assistant",
          label: "Name",
          under: null,
          group: "",
          groupAbout: "",
          hint: [],
          status: null,
          value: {
            kind: "text",
            text: "Dotori",
            longest: 20,
            lines: false,
            blank: "",
            digits: false,
          },
        },
        {
          id: "language",
          label: "Language",
          under: "Spoken everywhere",
          group: "Voice",
          groupAbout: "How it talks",
          hint: [],
          status: null,
          value: {
            kind: "choice",
            chosen: "en",
            options: [{ id: "en", label: "English", also: "US", usual: true }],
            blank: "Pick one",
            longest: 200,
          },
        },
        {
          id: "later",
          label: "Later",
          under: null,
          group: "",
          groupAbout: "",
          hint: [],
          status: null,
          value: { kind: "shown", text: "?", about: "" },
        },
        {
          id: "source",
          label: "Source",
          under: null,
          group: "",
          groupAbout: "",
          hint: [],
          status: null,
          value: { kind: "link", text: "code", url: "https://example.com" },
        },
        {
          id: "odd",
          label: "Odd",
          under: null,
          group: "",
          groupAbout: "",
          hint: [],
          status: null,
          value: { kind: "shown", text: "odd", about: "" },
        },
        {
          id: "key",
          label: "Key",
          under: null,
          group: "",
          groupAbout: "",
          hint: [],
          status: null,
          value: { kind: "secret", set: false, blank: "sk-…" },
        },
        {
          id: "built",
          label: "Built in",
          under: null,
          group: "",
          groupAbout: "",
          hint: [],
          status: null,
          value: { kind: "shown", text: "KURE", about: "For Korean" },
        },
        {
          id: "more",
          label: "More",
          under: null,
          group: "",
          groupAbout: "",
          hint: [],
          status: null,
          value: { kind: "opens", part: "index" },
        },
      ],
      empty: "",
      note: "Too long",
      late: true,
    },
  });
});

test("a settings part tells the steps of a messenger, what is wrong with it, and only pages of the web", () => {
  const shown = {
    kind: "settings_shown",
    page: {
      part: "messengers",
      title: "Messengers",
      about: "Answers there too",
      rows: [
        {
          id: "slack",
          label: "Slack",
          status: { tone: "danger", text: "The token is wrong" },
          hint: [{ text: "Ask " }, { text: "a.example", url: "tel:1" }, 3],
          value: {
            kind: "steps",
            steps: [[{ text: "b.example", url: "https://b.example" }], "odd"],
          },
        },
      ],
    },
  };

  expect(heardEvent(JSON.stringify(shown), "1", read)).toEqual({
    kind: "settings",
    page: {
      part: "messengers",
      title: "Messengers",
      about: "Answers there too",
      rows: [
        {
          id: "slack",
          label: "Slack",
          under: null,
          group: "",
          groupAbout: "",
          hint: [
            { text: "Ask ", url: "" },
            { text: "a.example", url: "" },
          ],
          status: {
            tone: "danger",
            text: "The token is wrong",
            needsLogin: false,
          },
          value: {
            kind: "steps",
            steps: [[{ text: "b.example", url: "https://b.example" }], []],
          },
        },
      ],
      empty: "",
      note: null,
      late: false,
    },
  });
});

test("the runners of a PC are read with the form being filled in, and only a web page is opened to sign in", () => {
  const shown = {
    kind: "settings_shown",
    page: {
      part: "sub_sessions",
      title: "Sub-sessions",
      rows: [
        {
          id: "runners",
          label: "",
          value: {
            kind: "runners",
            items: [
              { id: "one", kind: "codex", label: "Codex" },
              {
                id: "two",
                kind: "pi",
                label: "Pi",
                model: "Default",
                account: "a@example.com",
                state: { tone: "warn", text: "Sign in" },
              },
            ],
            kinds: [{ id: "pi", name: "Pi", about: "Runs models" }],
            form: {
              kind: "codex",
              label: "Codex 2",
              model: "",
              models: [{ id: "", label: "Default" }],
              accounts: [{ name: "Default", chosen: true }],
              login: { said: "Waiting", url: "file:///etc", takes_code: true },
            },
          },
        },
      ],
    },
  };

  const heard = heardEvent(JSON.stringify(shown), "1", read);
  expect(heard?.kind === "settings" ? heard.page.rows[0]?.value : null).toEqual(
    {
      kind: "runners",
      items: [
        {
          id: "one",
          kind: "codex",
          label: "Codex",
          model: null,
          account: "",
          state: null,
        },
        {
          id: "two",
          kind: "pi",
          label: "Pi",
          model: "Default",
          account: "a@example.com",
          state: { tone: "warn", text: "Sign in" },
        },
      ],
      kinds: [{ id: "pi", label: "Pi", about: "Runs models" }],
      form: {
        id: "",
        kind: "codex",
        label: "Codex 2",
        model: "",
        models: [{ id: "", label: "Default", also: "", usual: false }],
        accounts: [{ id: "", name: "Default", chosen: true, state: null }],
        skips: null,
        login: {
          said: "Waiting",
          url: "",
          shown: "",
          code: "",
          takesCode: true,
        },
        note: null,
      },
    },
  );
});

test("the linked devices of a PC are read with the open invite and its picture", () => {
  const shown = {
    kind: "settings_shown",
    page: {
      part: "devices",
      rows: [
        {
          id: "devices",
          value: {
            kind: "devices",
            items: [
              { id: "k", name: "Laptop", state: "Connected", link: "linked" },
            ],
            invite: {
              code: "dotori://a#b",
              qr: { side: 9, path: "M4 4h1v1h-1z" },
              said: "10 minutes",
              ways: [{ id: "local", label: "Wi-Fi", address: "192.0.2.1:1" }],
            },
            note: { text: "Laptop joined", good: true },
          },
        },
      ],
    },
  };

  const heard = heardEvent(JSON.stringify(shown), "1", read);
  expect(heard?.kind === "settings" ? heard.page.rows[0]?.value : null).toEqual(
    {
      kind: "devices",
      items: [
        {
          id: "k",
          name: "Laptop",
          address: "",
          browser: false,
          state: "Connected",
          link: "linked",
        },
      ],
      invite: {
        code: "dotori://a#b",
        qr: { side: 9, path: "M4 4h1v1h-1z" },
        said: "10 minutes",
        guest: "",
        guests: [],
        way: "",
        ways: [{ id: "local", label: "Wi-Fi", address: "192.0.2.1:1" }],
      },
      note: { text: "Laptop joined", good: true },
    },
  );
});

test("a phone asks for a settings part and sets one of its rows", () => {
  expect(JSON.parse(settingsLine("general"))).toEqual({
    kind: "settings",
    part: "general",
  });
  expect(
    JSON.parse(setSettingLine("general", "assistant", "밤톨", null)),
  ).toEqual({
    kind: "set_setting",
    part: "general",
    row: "assistant",
    value: "밤톨",
  });
  expect(
    JSON.parse(setSettingLine("instructions", "instructions", "b", "a")),
  ).toEqual({
    kind: "set_setting",
    part: "instructions",
    row: "instructions",
    value: "b",
    was: "a",
  });
});

test("a handed job reads as its card, and how it goes as its news", () => {
  expect(
    heardEvent(
      '{"kind":"job","id":"j1","title":"Weekly weather","brief":" List the week by day. ","at":5,"ran":{"pc":"work","agent":"codex","provider":"Codex"}}',
      "1",
      read,
    ),
  ).toEqual({
    kind: "job",
    job: {
      id: "j1",
      title: "Weekly weather",
      brief: "List the week by day.",
      at: 5,
      ended: null,
      ran: { pc: "work", agent: "codex", provider: "Codex", model: null },
    },
  });
  expect(
    heardEvent(
      '{"kind":"job_now","now":{"id":"j1","started":10,"steps":[{"at":20,"said":"Searched"},{"at":30,"said":"Wrote notes.md"}],"count":5,"ended":{"at":40,"finished":true},"ran":{"pc":"work","agent":"claude-code","provider":"Claude Code","model":"sonnet"}}}',
      "2",
      read,
    ),
  ).toEqual({
    kind: "jobNow",
    now: {
      id: "j1",
      started: 10,
      steps: [
        { id: "3", at: 20, said: "Searched" },
        { id: "4", at: 30, said: "Wrote notes.md" },
      ],
      count: 5,
      ended: {
        at: 40,
        finished: true,
        stopped: false,
        noModel: false,
        limit: null,
      },
      ran: {
        pc: "work",
        agent: "claude-code",
        provider: "Claude Code",
        model: "sonnet",
      },
    },
  });
  expect(
    heardEvent(
      '{"kind":"job_now","now":{"id":"j1","started":10,"steps":[],"count":0,"ended":{"at":45,"finished":false,"stopped":true},"ran":{"pc":"work"}}}',
      "5",
      read,
    ),
  ).toEqual({
    kind: "jobNow",
    now: {
      id: "j1",
      started: 10,
      steps: [],
      count: 0,
      ended: {
        at: 45,
        finished: false,
        stopped: true,
        noModel: false,
        limit: null,
      },
      ran: null,
    },
  });
  expect(JSON.parse(stopJobLine("j1"))).toEqual({
    kind: "stop_job",
    id: "j1",
  });
  expect(heardEvent('{"kind":"job_stop_failed","id":"j1"}', "6", read)).toEqual(
    {
      kind: "jobStopFailed",
      id: "j1",
    },
  );
  expect(
    heardEvent('{"kind":"job_stop_failed","id":""}', "7", read),
  ).toBeNull();
  expect(
    heardEvent('{"kind":"job","id":"","title":"x"}', "3", read),
  ).toBeNull();
  expect(
    heardEvent('{"kind":"job_now","now":{"id":""}}', "4", read),
  ).toBeNull();
});

test("the PCs the phone may open read with where each is, and nonsense is left out", () => {
  expect(
    heardEvent(
      JSON.stringify({
        kind: "pcs",
        pcs: [
          { key: "a", name: "Desk", address: "10.0.0.2:7000" },
          { key: "b", name: "Laptop" },
          { name: "no key" },
          7,
        ],
        gone: ["c", 1],
      }),
      "1",
      read,
    ),
  ).toEqual({
    kind: "pcs",
    pcs: [
      { key: "a", name: "Desk", address: "10.0.0.2:7000" },
      { key: "b", name: "Laptop", address: null },
    ],
    gone: ["c"],
  });
});

test("topic events and commands match the PC wire format", () => {
  expect(
    heardEvent(
      JSON.stringify({
        kind: "topics",
        list: [
          {
            id: "work",
            name: "업무",
            preview: "정리했어요",
            last_at: 100,
            unread: true,
            instructions: "존댓말로 답해 줘",
          },
          {
            id: "life",
            name: "생활",
            preview: null,
            last_at: 0,
            unread: false,
          },
          { id: "", name: "empty" },
        ],
        default_unread: true,
        arranges: true,
        instructs: true,
        default_instructions: "짧게",
      }),
      "1",
      read,
    ),
  ).toEqual({
    kind: "topics",
    list: [
      {
        id: "work",
        name: "업무",
        preview: "정리했어요",
        lastAt: 100,
        unread: true,
        instructions: "존댓말로 답해 줘",
      },
      {
        id: "life",
        name: "생활",
        preview: null,
        lastAt: 0,
        unread: false,
        instructions: "",
      },
    ],
    defaultUnread: true,
    arranges: true,
    instructs: true,
    defaultInstructions: "짧게",
  });
  expect(heardEvent('{"kind":"topics","list":[]}', "1", read)).toEqual({
    kind: "topics",
    list: [],
    defaultUnread: false,
    arranges: false,
    instructs: false,
    defaultInstructions: "",
  });

  expect(heardEvent('{"kind":"topic","topic":"work"}', "2", read)).toEqual({
    kind: "topic",
    topic: "work",
  });
  expect(heardEvent('{"kind":"topic"}', "3", read)).toEqual({
    kind: "topic",
    topic: null,
  });

  expect(JSON.parse(openTopicLine("work"))).toEqual({
    kind: "open_topic",
    topic: "work",
  });
  expect(JSON.parse(openTopicLine(null))).toEqual({
    kind: "open_topic",
  });
  expect(JSON.parse(addTopicLine("여행"))).toEqual({
    kind: "add_topic",
    name: "여행",
  });
  expect(JSON.parse(removeTopicLine("work"))).toEqual({
    kind: "remove_topic",
    id: "work",
  });
  expect(JSON.parse(instructTopicLine("work", "길게", "짧게"))).toEqual({
    kind: "instruct_topic",
    id: "work",
    before: "길게",
    instructions: "짧게",
  });
  expect(JSON.parse(instructTopicLine(null, "", ""))).toEqual({
    kind: "instruct_topic",
    before: "",
    instructions: "",
  });
  expect(JSON.parse(arrangeTopicsLine(["life", "work"]))).toEqual({
    kind: "arrange_topics",
    ids: ["life", "work"],
  });
  expect(JSON.parse(sayLine("hello", null, [], "m1", "work"))).toEqual({
    kind: "say",
    text: "hello",
    id: "m1",
    topic: "work",
  });
  expect(JSON.parse(retryLine("work"))).toEqual({
    kind: "retry",
    topic: "work",
  });
  expect(JSON.parse(retryLine(null))).toEqual({
    kind: "retry",
  });
  expect(JSON.parse(watchedLine(true, "work"))).toEqual({
    kind: "watched",
    watched: true,
    topic: "work",
  });
  expect(
    heardEvent(
      JSON.stringify({
        kind: "found",
        query: "보고서",
        found: {
          hits: [
            {
              id: "r9",
              nth: 0,
              who: "도토리",
              text: "보고서 정리",
              marks: [],
              day: "오늘",
              topic: "업무",
            },
          ],
          none: "없음",
        },
      }),
      "4",
      read,
    ),
  ).toEqual({
    kind: "found",
    query: "보고서",
    before: null,
    found: {
      hits: [
        {
          id: "r9:0",
          record: "r9",
          nth: 0,
          who: "도토리",
          text: "보고서 정리",
          marks: [],
          day: "오늘",
          topic: "업무",
        },
      ],
      next: null,
      none: "없음",
      failed: null,
    },
  });
});

test("a channel's line keeps the channel it is from, and only lines and cards come that way", () => {
  const from = (line: object) =>
    heardEvent(
      JSON.stringify({ kind: "from", topic: "t1", name: "업무", line }),
      "1",
      read,
    );
  expect(from({ kind: "decided", id: 7, ok: true })).toEqual({
    kind: "from",
    from: { topic: "t1", name: "업무" },
    event: { kind: "decided", id: 7, ok: true },
  });
  expect(from({ kind: "reply", text: "hi", files: [], at: 3 })).toMatchObject({
    kind: "from",
    event: { kind: "line", line: { text: "hi", speaker: "assistant" } },
  });
  expect(
    from({
      kind: "traffic",
      channel: "topic",
      place: "req:default:t1:1",
      who: "dotori",
      text: "올렸어요",
      at: 4,
    }),
  ).toMatchObject({
    kind: "from",
    event: { kind: "line", line: { text: "올렸어요", speaker: "assistant" } },
  });
  expect(
    from({
      kind: "traffic",
      channel: "topic",
      place: "req:default:t1:1",
      who: "dotori",
      text: "",
      files: ["/home/me/report.pdf"],
      at: 5,
    }),
  ).toMatchObject({
    kind: "from",
    event: {
      kind: "line",
      line: { files: [{ id: "/home/me/report.pdf", name: "report.pdf" }] },
    },
  });
  expect(from({ kind: "working", busy: true })).toBeNull();
  expect(
    from({ kind: "from", topic: "t2", name: "집", line: { kind: "retried" } }),
  ).toBeNull();
});

const HER_PC = { key: "a".repeat(64), name: "Desk", addresses: ["a"] };

function talkingPc(lines: readonly string[]) {
  const stub = stubCalls();
  let left = lines;
  const calls: RustCalls = {
    ...stub.calls,
    open: () =>
      Promise.resolve({
        say: () => true,
        next() {
          const [first, ...rest] = left;
          left = rest;
          return Promise.resolve(first);
        },
        close: () => {},
        address: () => "a",
      }),
  };
  return calls;
}

async function talked(lines: readonly string[]) {
  const vault = memoryVault();
  const files = memoryDrawer();
  const pairing = rustPairing(talkingPc(lines), vault, files, "Phone");
  await pairing.join("c");
  await pairing.keep([HER_PC]);
  const opened = await pairing.open(HER_PC);
  const heard: LinkEvent[] = [];
  if (opened.kind === "opened") {
    opened.link.open((event) => heard.push(event));
  }
  await Bun.sleep(5);
  return { vault, files, heard };
}

const SAID_ONCE = [
  '{"kind":"persona","persona":{"name":"밤이","kind":"acorn","texture":"plain","body":"a","top":"b"}}',
  '{"kind":"owner","text":"치과 예약했어?","at":5}',
  '{"kind":"working","busy":true}',
  '{"kind":"live","at":9}',
];

test("a phone that starts again recalls the conversation with the ids the PC's record will have", async () => {
  const { vault, files, heard } = await talked(SAID_ONCE);
  const again = rustPairing(stubCalls().calls, vault, files, "Phone");
  expect(again.recall()).toBeNull();
  expect(await again.kept()).toEqual([HER_PC]);
  const recalled = again.recall() ?? [];
  expect(recalled.map((event) => event.kind)).toEqual([
    "recalling",
    "persona",
    "line",
    "recalled",
  ]);
  expect(recalled.filter((event) => event.kind === "line")).toEqual(
    heard.filter((event) => event.kind === "line"),
  );
});

test("what the phone keeps is sealed, and joining a PC anew leaves none of it", async () => {
  const { vault, files } = await talked(SAID_ONCE);
  const written = files.names().map((name) => files.read(name) ?? "");
  expect(written.length).toBeGreaterThan(0);
  expect(written.filter((words) => words.includes("치과"))).toEqual([]);
  const seal = await vault.read(SHELF);

  const { calls } = stubCalls();
  calls.newSeal();
  const pairing = rustPairing(calls, vault, files, "Phone");
  await pairing.join("c");
  expect(files.names()).toEqual([]);
  expect(await vault.read(SHELF)).not.toBe(seal);
  expect(pairing.recall()).toBeNull();
});

test("a PC that says the owner took the phone away is told apart from one that is not reached", async () => {
  const { vault, files } = await talked(SAID_ONCE);
  async function opened(tag: string) {
    const { calls } = stubCalls();
    const pairing = rustPairing(
      { ...calls, open: () => Promise.reject({ tag }) },
      vault,
      files,
      "Phone",
    );
    await pairing.kept();
    return { pairing, opened: await pairing.open(HER_PC) };
  }
  expect((await opened("Refused")).opened).toEqual({
    kind: "failed",
    why: "refused",
  });
  const removed = await opened("Removed");
  expect(removed.opened).toEqual({ kind: "removed" });
  expect(removed.pairing.recall()).not.toBeNull();
  await removed.pairing.forget();
  expect(removed.pairing.recall()).toBeNull();
  expect(files.names()).toEqual([]);
});

test("a kept conversation that cannot be read leaves the phone to start without one", async () => {
  const { vault, files } = await talked(SAID_ONCE);
  for (const name of files.names()) {
    files.write(name, "torn");
  }
  const pairing = rustPairing(stubCalls().calls, vault, files, "Phone");
  expect(await pairing.kept()).toEqual([HER_PC]);
  expect(pairing.recall()).toBeNull();
});

test("an ask the PC failed to answer names the page it was for, and one it does not know is passed over", () => {
  const heard = (page: object) =>
    heardEvent(JSON.stringify({ kind: "unanswered", ...page }), "1", read);
  expect(heard({ page: "settings", part: "general" })).toEqual({
    kind: "unanswered",
    page: { page: "settings", part: "general" },
  });
  expect(heard({ page: "vault" })).toEqual({
    kind: "unanswered",
    page: { page: "vault" },
  });
  expect(heard({ page: "connectors" })).toEqual({
    kind: "unanswered",
    page: { page: "connectors" },
  });
  expect(heard({ page: "settings", part: "nope" })).toBeNull();
  expect(heard({ page: "later" })).toBeNull();
});

test("a file is read by its place on the PC, a piece at a time", () => {
  expect(JSON.parse(readFileLine("C:\\a\\b.png", 3))).toEqual({
    kind: "read_file",
    path: "C:\\a\\b.png",
    at: 3,
  });
});

test("a usage limit that ended a job is read with its reset, or without one", () => {
  const limitOf = (limit: string) => {
    const event = heardEvent(
      `{"kind":"job_now","now":{"id":"j1","started":10,"steps":[],"count":0,"ended":{"at":45,"finished":false${limit}}}}`,
      "1",
      read,
    );
    return event?.kind === "jobNow" ? event.now.ended?.limit : undefined;
  };
  expect(limitOf(',"limit":{"resets":90}')).toEqual({ resets: 90 });
  expect(limitOf(',"limit":{}')).toEqual({ resets: null });
  expect(limitOf("")).toBeNull();
});

test("the sign-in to a connector crosses the line both ways", () => {
  expect(JSON.parse(connectorLoginLine({ kind: "card", id: 5 }))).toEqual({
    kind: "connector_login",
    step: { kind: "card", id: 5 },
  });
  expect(
    JSON.parse(
      connectorLoginLine({
        kind: "start",
        name: "notion",
        clientId: "own",
        clientSecret: "hidden",
      }),
    ),
  ).toEqual({
    kind: "connector_login",
    step: {
      kind: "start",
      name: "notion",
      client_id: "own",
      client_secret: "hidden",
    },
  });
  const heard = heardEvent(
    JSON.stringify({
      kind: "connectors_listed",
      list: {
        empty: "",
        late: true,
        login: {
          item: "mcp:notion",
          going: true,
          said: "Finish signing in",
          url: "https://login.example.com/authorize",
        },
      },
    }),
    "1",
    read,
  );
  expect(heard?.kind === "connectors" ? heard.list : null).toMatchObject({
    late: true,
    login: {
      item: "mcp:notion",
      fromForm: false,
      going: true,
      alarm: false,
      url: "https://login.example.com/authorize",
      asksClient: false,
    },
  });
});

test("what came of a card reaches the talk worded, and an unworded one stays a turn", () => {
  const said = {
    kind: "traffic",
    channel: "decision",
    place: "ask_owner_to_add",
    who: "dotori",
    text: "The owner added it.",
    at: 1,
  };
  const heard = (more: object) =>
    heardEvent(JSON.stringify({ ...said, ...more }), "1", read);
  expect(heard({})).toEqual({ kind: "turn" });
  expect(
    heard({ came: { said: "연결했어요", card: 5, connector: true } }),
  ).toEqual({
    kind: "outcome",
    outcome: { said: "연결했어요", under: "", card: 5, connector: true },
  });
});

test("words are read only once a line or a card that shows them is drawn", () => {
  const drawn: string[] = [];
  const events = recalledFrom(
    [
      JSON.stringify({ kind: "reply", text: "hi", at: 1 }),
      JSON.stringify({ kind: "ran", id: 1, face: { body: "done" } }),
    ],
    (text) => {
      drawn.push(text);
      return plainBlocks(text);
    },
  );
  expect(drawn).toEqual([]);
  const [, said, ran] = events;
  expect(said?.kind === "line" && said.line.blocks).toEqual(plainBlocks("hi"));
  expect(ran?.kind === "ran" && ran.came?.body).toEqual(plainBlocks("done"));
  expect(drawn).toEqual(["hi", "done"]);
});
