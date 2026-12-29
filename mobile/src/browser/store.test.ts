import { expect, test } from "bun:test";
import type { Link, LinkEvent } from "../link/link";
import { holdLines, letGoLine, moveLine, type ScreenState } from "./screen";
import { asksOwner, browserStore, FRAME_EVERY_MS } from "./store";

const IDLE: ScreenState = {
  mode: "agent",
  url: null,
  asked: null,
  login: null,
  card: null,
  picker: null,
};

const STILL = {
  addEventListener: () => ({ remove: () => {} }),
};

function turning() {
  let heard: ((state: string) => void) | null = null;
  return {
    appState: {
      addEventListener(_: "change", listener: (state: string) => void) {
        heard = listener;
        return {
          remove: () => {
            heard = null;
          },
        };
      },
    },
    turn: (state: string) => heard?.(state),
  };
}

function screenLink() {
  const said: string[] = [];
  let receive: ((event: LinkEvent) => void) | null = null;
  const link: Link = {
    open(hear) {
      receive = hear;
      return () => {
        receive = null;
      };
    },
    say: () => false,
    decide: () => false,
    retry: () => false,
    stopJob: () => false,
    readFile: () => false,
    answerForm: () => false,
    watchScreen() {
      said.push("watch");
      return true;
    },
    nextFrame() {
      said.push("frame");
      return true;
    },
    toScreen(line) {
      said.push(line);
      return true;
    },
    glance: () => false,
    find: () => false,
    past: () => false,
    routines: () => false,
    turnRoutine: () => false,
    removeRoutine: () => false,
    skills: () => false,
    skill: () => false,
    removeSkill: () => false,
    memory: () => false,
    fact: () => false,
    forgetFact: () => false,
    splitFact: () => false,
    settings: () => false,
    setSetting: () => false,
    vault: () => false,
    changeSecret: () => false,
    forgetSecret: () => false,
    changeSite: () => false,
    unlinkSite: () => false,
    connectors: () => false,
    addConnector: () => false,
    changeConnector: () => false,
    removeConnector: () => false,
    setScriptConnectorAsk: () => false,
    removeScriptConnector: () => false,
    usage: () => false,
    watched: () => false,
    notices: () => false,
    recall: () => false,
    openTopic: () => false,
    addTopic: () => false,
    removeTopic: () => false,
    instructTopic: () => false,
    arrangeTopics: () => false,
    close() {},
  };
  function send(event: LinkEvent) {
    receive?.(event);
  }
  function shows(state: ScreenState) {
    send({ kind: "screen", said: { kind: "state", state } });
  }
  return { link, said, send, shows };
}

test("the phone watches the screen as it starts and after each reconnect", () => {
  const { link, said, send } = screenLink();
  const store = browserStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  expect(said).toEqual(["watch"]);
  send({ kind: "again" });
  expect(said).toEqual(["watch", "watch"]);
  unsubscribe();
});

test("an answered card stays gone until the browser shows another", () => {
  const { link, said, shows } = screenLink();
  const store = browserStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  const card = {
    kind: "logIn",
    id: 4,
    site: "Shop",
    accounts: [{ id: "0", name: "mina" }],
    host: "shop.example.com",
    path: "/",
  } as const;
  shows({ ...IDLE, card });
  expect(asksOwner(store.snapshot())).toBe(true);
  store.allow(4, true, false, 0);
  expect(said.at(-1)).toBe(
    JSON.stringify({
      kind: "fill",
      id: 4,
      allow: true,
      trust: false,
      account: 0,
    }),
  );
  expect(store.snapshot().card).toBeNull();
  shows({ ...IDLE, card });
  expect(store.snapshot().card).toBeNull();
  shows({ ...IDLE, card: { ...card, id: 5 } });
  expect(store.snapshot().card?.id).toBe(5);
  unsubscribe();
});

test("a screen that went away asks nothing", () => {
  const { link, send, shows } = screenLink();
  const store = browserStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  shows({ ...IDLE, login: { id: 1, site: "https://a.example", again: false } });
  expect(store.snapshot().login?.id).toBe(1);
  send({ kind: "screenDown" });
  expect(store.snapshot().down).toBe(true);
  expect(asksOwner(store.snapshot())).toBe(false);
  unsubscribe();
});

test("a message puts off the card and the page the browser asks about", () => {
  const { link, said, shows } = screenLink();
  const store = browserStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  const card = {
    kind: "logIn",
    id: 4,
    site: "Shop",
    accounts: [{ id: "0", name: "mina" }],
    host: "shop.example.com",
    path: "/",
  } as const;
  shows({ ...IDLE, card, asked: { id: 7, text: "check" } });
  store.putOff();
  expect(said.slice(-2)).toEqual([
    JSON.stringify({ kind: "fill", id: 4, later: true }),
    JSON.stringify({ kind: "ask", id: 7, later: true }),
  ]);
  expect(asksOwner(store.snapshot())).toBe(false);
  store.putOff();
  expect(said.filter((one) => one.includes("later"))).toHaveLength(2);
  shows({ ...IDLE, mode: "owner", asked: { id: 8, text: "again" } });
  store.putOff();
  expect(said.filter((one) => one.includes("later"))).toHaveLength(2);
  unsubscribe();
});

test("pictures are asked for one at a time while the page asks the owner", async () => {
  const { link, said, send, shows } = screenLink();
  const store = browserStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  shows(IDLE);
  expect(said.filter((one) => one === "frame")).toHaveLength(0);
  shows({ ...IDLE, asked: { id: 7, text: "check" } });
  shows({ ...IDLE, asked: { id: 7, text: "check" } });
  expect(said.filter((one) => one === "frame")).toHaveLength(1);
  const picture = { uri: "data:,", width: 1, height: 1 };
  send({ kind: "screen", said: { kind: "frame", picture } });
  expect(store.snapshot().picture).toEqual(picture);
  expect(said.filter((one) => one === "frame")).toHaveLength(1);
  await Bun.sleep(FRAME_EVERY_MS + 50);
  expect(said.filter((one) => one === "frame")).toHaveLength(2);
  store.putOff();
  expect(said.at(-1)).toBe(JSON.stringify({ kind: "ask", id: 7, later: true }));
  expect(store.snapshot().asked).toBeNull();
  unsubscribe();
});

test("holding the page takes it once and gives it back with the ask", () => {
  const { link, said, send, shows } = screenLink();
  const store = browserStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  const asked = { id: 7, text: "check" };
  shows({ ...IDLE, asked });
  store.input(['{"kind":"text","text":"early"}']);
  expect(said).not.toContain('{"kind":"text","text":"early"}');
  store.hold(true);
  expect(said.filter((one) => one === '{"kind":"take"}')).toHaveLength(1);
  shows({ ...IDLE, mode: "waiting", asked });
  shows({ ...IDLE, mode: "owner", asked });
  shows({ ...IDLE, mode: "owner", asked });
  expect(said.filter((one) => one.includes('"size"'))).toHaveLength(0);
  expect(said.filter((one) => one === '{"kind":"take"}')).toHaveLength(1);
  const frames = said.filter((one) => one === "frame").length;
  const picture = { uri: "data:,", width: 390, height: 700 };
  send({ kind: "screen", said: { kind: "frame", picture } });
  expect(said.filter((one) => one === "frame")).toHaveLength(frames + 1);
  store.input(['{"kind":"text","text":"a"}']);
  expect(said.at(-1)).toBe('{"kind":"text","text":"a"}');
  store.hold(false);
  expect(said.at(-1)).toBe(JSON.stringify({ kind: "give", ask: 7 }));
  expect(store.snapshot().asked).toBeNull();
  unsubscribe();
});

test("a picker shows only while the owner holds the page, and a pick closes it", () => {
  const { link, said, shows } = screenLink();
  const store = browserStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  const picker = { id: "files@1,2", kind: "files" } as const;
  shows({ ...IDLE, picker });
  expect(store.snapshot().picker).toBeNull();
  store.hold(true);
  shows({ ...IDLE, mode: "owner", picker });
  expect(store.snapshot().picker).toEqual(picker);
  store.pickCancel();
  expect(said.at(-1)).toBe(JSON.stringify({ kind: "pick", cancel: true }));
  expect(store.snapshot().picker).toBeNull();
  store.hold(false);
  expect(said.at(-1)).toBe(JSON.stringify({ kind: "give" }));
  unsubscribe();
});

test("the phone gives the page back while it is away, and takes it again on its return", () => {
  const { link, said, shows } = screenLink();
  const { appState, turn } = turning();
  const store = browserStore(link, appState);
  const unsubscribe = store.subscribe(() => {});
  const asked = { id: 7, text: "check" };
  shows({ ...IDLE, asked });
  store.hold(true);
  shows({ ...IDLE, mode: "owner", asked });
  const takes = () => said.filter((one) => one === '{"kind":"take"}').length;
  expect(takes()).toBe(1);

  turn("background");
  expect(said.at(-1)).toBe(JSON.stringify({ kind: "give" }));
  shows({ ...IDLE, asked });
  store.input(['{"kind":"text","text":"away"}']);
  expect(said).not.toContain('{"kind":"text","text":"away"}');

  turn("active");
  expect(takes()).toBe(2);
  shows({ ...IDLE, mode: "owner", asked });
  store.hold(false);
  expect(said.at(-1)).toBe(JSON.stringify({ kind: "give", ask: 7 }));
  unsubscribe();
});

test("no picture is asked for while the phone is away", () => {
  const { link, said, send, shows } = screenLink();
  const { appState, turn } = turning();
  const store = browserStore(link, appState);
  const unsubscribe = store.subscribe(() => {});
  store.hold(true);
  shows({ ...IDLE, mode: "owner" });
  turn("background");
  const frames = said.filter((one) => one === "frame").length;
  send({
    kind: "screen",
    said: { kind: "frame", picture: { uri: "data:,", width: 1, height: 1 } },
  });
  expect(said.filter((one) => one === "frame")).toHaveLength(frames);
  unsubscribe();
});

test("a pulled-down menu or a call keeps the page, and leaving mid-drag lets the button go", () => {
  const { link, said, shows } = screenLink();
  const { appState, turn } = turning();
  const store = browserStore(link, appState);
  const unsubscribe = store.subscribe(() => {});
  store.hold(true);
  shows({ ...IDLE, mode: "owner" });
  const gives = () => said.filter((one) => one.includes('"give"')).length;

  turn("inactive");
  expect(gives()).toBe(0);
  turn("active");

  store.input(holdLines({ x: 10, y: 20 }));
  store.input([moveLine({ x: 30, y: 40 })]);
  turn("background");
  expect(said.slice(-2)).toEqual([
    letGoLine({ x: 30, y: 40 }),
    JSON.stringify({ kind: "give" }),
  ]);

  turn("active");
  shows({ ...IDLE, mode: "owner" });
  store.input(holdLines({ x: 5, y: 5 }));
  store.input([letGoLine({ x: 6, y: 6 })]);
  store.hold(false);
  expect(said.filter((one) => one === letGoLine({ x: 6, y: 6 }))).toHaveLength(
    1,
  );
  unsubscribe();
});
