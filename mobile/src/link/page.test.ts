import { expect, jest, test } from "bun:test";
import {
  PING_MS,
  SILENT_MS,
  webCalls,
  type Ears,
  type PageLine,
  type PageRust,
} from "./page";
import { oneTab, type Tab } from "./tab";

const DEVICE = { key: "k", device: "web-1", name: "Browser" };
const HOST = "100.64.0.1:47820";
const EMPTY = new Uint8Array(0);

const ALWAYS: Tab = { turn: () => Promise.resolve(), held: () => () => {} };

function words(text: string): ArrayBuffer {
  return new TextEncoder().encode(text).buffer;
}

function rustLine(said: string[]): PageLine {
  let open = false;
  let out: Uint8Array<ArrayBuffer> = new TextEncoder().encode("hello");
  return {
    take() {
      const bytes = out;
      out = EMPTY;
      return bytes;
    },
    hear(bytes) {
      const heard = new TextDecoder().decode(bytes);
      if (heard === "gone") {
        throw "Removed";
      }
      const first = !open;
      open = true;
      return first ? [] : [heard];
    },
    pcName: () => (open ? "PC" : undefined),
    say(line) {
      out = new TextEncoder().encode(line);
      return true;
    },
    ping() {
      said.push("ping");
      return true;
    },
    free: () => {},
  };
}

function calling(tab: Tab = ALWAYS, link: string | null = null) {
  const pings: string[] = [];
  const sent: string[] = [];
  const dialed: {
    readonly path: string;
    readonly ears: Ears;
    closed: boolean;
  }[] = [];
  const rust: PageRust = {
    newKey: () => "k",
    deviceOf: () => "web-1",
    codeKey: () => "pc",
    PageLine: { open: () => rustLine(pings), join: () => rustLine(pings) },
    newSeal: () => "seal",
    sealWords: () => undefined,
    openWords: () => undefined,
    blocks: () => "[]",
    typed: () => "[]",
  };
  const calls = webCalls(rust, {
    host: HOST,
    tab,
    ask: () => Promise.resolve(link),
    dial(path, ears) {
      const socket = { path, ears, closed: false };
      dialed.push(socket);
      return {
        send: (bytes) => sent.push(new TextDecoder().decode(bytes)),
        close() {
          socket.closed = true;
        },
      };
    },
  });
  return { calls, dialed, sent, pings };
}

function tagOf(failing: Promise<unknown>): Promise<unknown> {
  return failing.then(
    () => null,
    (thrown: unknown) =>
      typeof thrown === "object" && thrown !== null
        ? Reflect.get(thrown, "tag")
        : null,
  );
}

async function settle() {
  for (let turn = 0; turn < 5; turn += 1) {
    await Promise.resolve();
  }
}

async function opened(tab?: Tab) {
  const made = calling(tab);
  const opening = made.calls.open(DEVICE, "pc", [HOST]);
  await settle();
  const ears = made.dialed[0]?.ears;
  if (ears === undefined) {
    throw new Error("nothing was dialed");
  }
  ears.opened();
  ears.heard(words("hello back"));
  return { ...made, ears, line: await opening };
}

test("a line gives what it heard in order, and nothing more once it ends", async () => {
  const { line, ears, sent } = await opened();
  ears.heard(words("one"));
  ears.heard(words("two"));
  expect(await line.next()).toBe("one");
  expect(await line.next()).toBe("two");
  expect(line.say("mine")).toBe(true);
  expect(sent.filter((one) => one !== "")).toEqual(["hello", "mine"]);
  const next = line.next();
  ears.closed();
  expect(await next).toBeUndefined();
  expect(line.say("late")).toBe(false);
});

test("a join ends once the PC hangs up, and before an answer it was refused", async () => {
  const { calls, dialed } = calling();
  const joining = calls.join(DEVICE, "http://pc/#code");
  dialed[0]?.ears.heard(words("hello back"));
  dialed[0]?.ears.closed();
  expect(await joining).toEqual({
    publicKey: "pc",
    name: "PC",
    address: HOST,
  });
  const refused = calls.join(DEVICE, "http://pc/#code");
  dialed[1]?.ears.closed();
  expect(await tagOf(refused)).toBe("Refused");
});

test("a PC that took the page away is told apart, and another PC is never dialed here", async () => {
  const { calls, dialed } = calling();
  const opening = calls.open(DEVICE, "pc", [HOST]);
  await settle();
  dialed[0]?.ears.heard(words("gone"));
  expect(await tagOf(opening)).toBe("Removed");
  expect(await tagOf(calls.open(DEVICE, "other", ["10.0.0.9:47820"]))).toBe(
    "Refused",
  );
  expect(dialed.length).toBe(1);
});

test("a quiet line is pinged, and a silent one ends", async () => {
  jest.useFakeTimers();
  try {
    const { line, dialed, pings } = await opened();
    jest.advanceTimersByTime(PING_MS + 1_000);
    expect(pings).toEqual(["ping"]);
    jest.advanceTimersByTime(SILENT_MS);
    expect(dialed[0]?.closed).toBe(true);
    expect(await line.next()).toBeUndefined();
  } finally {
    jest.useRealTimers();
  }
});

test("a tab lets go once another opens the line, and dials again when looked at", async () => {
  let told = () => {};
  let focus = () => {};
  const tab = oneTab(
    (then) => {
      told = then;
      return () => {};
    },
    (then) => {
      focus = then;
    },
    () => false,
  );
  const { calls, dialed } = await opened(tab);
  told();
  expect(dialed[0]?.closed).toBe(true);
  void calls.open(DEVICE, "pc", [HOST]).catch(() => {});
  await settle();
  expect(dialed.length).toBe(1);
  focus();
  await settle();
  expect(dialed.length).toBe(2);
});

test("a page the owner opened joins on the line kept for it", async () => {
  const link = `http://${HOST}/own/#${"a".repeat(64)}`;
  const { calls, dialed } = calling(ALWAYS, link);
  expect(await calls.welcomed?.()).toBe(link);
  void calls.join(DEVICE, link).catch(() => {});
  void calls.join(DEVICE, `http://${HOST}/#${"a".repeat(64)}`).catch(() => {});
  await settle();
  expect(dialed.map(({ path }) => path)).toEqual(["/own/line", "/line"]);
});

test("a page that is not known to be the owner's is given nothing", async () => {
  expect(await calling().calls.welcomed?.()).toBeNull();
  expect(await calling(ALWAYS, "<p>").calls.welcomed?.()).toBeNull();
});
