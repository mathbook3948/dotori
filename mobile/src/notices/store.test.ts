import { expect, test } from "bun:test";
import type { Link, LinkEvent, Preview, Seat } from "../link/link";
import { noticesStore, type Phone, type Shelf } from "./store";

const SEAT: Seat = {
  address: "ExponentPushToken[x]",
  seal: "c2VhbA==",
  pusher: "apple",
};

const REPLY: Preview = { tag: "reply", title: "도토리", body: "다 했어요" };

function testLink() {
  let receive: ((event: LinkEvent) => void) | null = null;
  const said: string[] = [];
  const link: Link = {
    open(listener) {
      receive = listener;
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
    watchScreen: () => false,
    nextFrame: () => false,
    toScreen: () => false,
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
    watched(watched) {
      said.push(`watched:${String(watched)}`);
      return true;
    },
    notices(stays, push) {
      said.push(`notices:${String(stays)}:${push?.address ?? "none"}`);
      return true;
    },
    recall: () => false,
    openTopic: () => false,
    addTopic: () => false,
    removeTopic: () => false,
    instructTopic: () => false,
    arrangeTopics: () => false,
    close() {},
  };
  return {
    link,
    said,
    send: (event: LinkEvent) => receive?.(event),
    open: () => receive !== null,
  };
}

function testShelf() {
  const shown: string[] = [];
  const shelf: Shelf = {
    show: (preview) => shown.push(`show:${preview.tag}:${preview.body}`),
    take: (tag) => shown.push(`take:${tag}`),
    takeAll: () => shown.push("takeAll"),
  };
  return { shelf, shown };
}

function testPhone(
  shelf: Shelf,
  seat: () => Promise<Seat | null> = () => Promise.resolve(null),
  stays = false,
) {
  let changed: ((state: string) => void) | null = null;
  let pairedNow = true;
  let pairing: (() => void) | null = null;
  let left = 0;
  let tap: ((tag: string | null) => void) | null = null;
  let chats = 0;
  const openedTopics: (string | null)[] = [];
  const phone: Phone = {
    shelf,
    seat,
    stays: () => stays,
    appState: {
      addEventListener(_type, listener) {
        changed = listener;
        return {
          remove: () => {
            changed = null;
          },
        };
      },
    },
    tapped(listener) {
      tap = listener;
      return {
        remove: () => {
          tap = null;
        },
      };
    },
    openChat: (topic) => {
      chats += 1;
      openedTopics.push(topic);
    },
    paired: {
      subscribe(listener) {
        pairing = listener;
        return () => {
          pairing = null;
        };
      },
      snapshot: () => pairedNow,
    },
    leave: () => {
      left += 1;
    },
  };
  return {
    phone,
    state: (state: string) => changed?.(state),
    tap: (tag: string | null = null) => tap?.(tag),
    chats: () => chats,
    openedTopics,
    listening: () => changed !== null && tap !== null && pairing !== null,
    unpair: () => {
      pairedNow = false;
      pairing?.();
    },
    left: () => left,
  };
}

async function settled() {
  await Promise.resolve();
  await Promise.resolve();
}

test("each connect tells the PC whether the chat is watched and how notices reach the phone", async () => {
  const fake = testLink();
  const notices = noticesStore(
    fake.link,
    testPhone(testShelf().shelf, () => Promise.resolve(SEAT), true).phone,
  );
  const leave = notices.subscribe(() => {});
  await settled();
  fake.send({ kind: "again" });
  await settled();
  expect(fake.said).toEqual([
    "watched:false",
    "notices:true:ExponentPushToken[x]",
    "watched:false",
    "notices:true:ExponentPushToken[x]",
  ]);
  leave();
  expect(fake.open()).toBe(false);
});

test("a phone in front stays on the line, with or without a push address", async () => {
  const fake = testLink();
  const notices = noticesStore(
    fake.link,
    testPhone(testShelf().shelf, () => Promise.reject(new Error("no project")))
      .phone,
  );
  notices.subscribe(() => {});
  await settled();
  expect(fake.said).toEqual(["watched:false", "notices:true:none"]);
});

test("the chat in front is watched, and anything else is not", () => {
  const fake = testLink();
  const { shelf, shown } = testShelf();
  const notices = noticesStore(fake.link, testPhone(shelf).phone);
  notices.subscribe(() => {});
  fake.said.length = 0;

  notices.onChat(true);
  expect(notices.snapshot()).toBe(true);
  notices.front(false);
  expect(notices.snapshot()).toBe(false);
  notices.front(true);
  notices.onChat(false);
  expect(notices.snapshot()).toBe(false);

  expect(fake.said).toEqual([
    "watched:true",
    "notices:false:none",
    "watched:false",
    "notices:true:none",
    "watched:true",
    "watched:false",
  ]);
  expect(shown).toEqual(["takeAll", "takeAll"]);
});

test("a notice shows only while the chat is not watched", () => {
  const fake = testLink();
  const { shelf, shown } = testShelf();
  const notices = noticesStore(fake.link, testPhone(shelf).phone);
  notices.subscribe(() => {});

  fake.send({ kind: "notice", preview: REPLY });
  notices.onChat(true);
  fake.send({ kind: "notice", preview: { ...REPLY, body: "또 했어요" } });

  expect(shown).toEqual(["show:reply:다 했어요", "takeAll"]);
});

test("the PC takes back one notice or all of them", () => {
  const fake = testLink();
  const { shelf, shown } = testShelf();
  const notices = noticesStore(fake.link, testPhone(shelf).phone);
  notices.subscribe(() => {});

  fake.send({ kind: "noticeGone", tag: "ask:7" });
  fake.send({ kind: "noticesGone" });

  expect(shown).toEqual(["take:ask:7", "takeAll"]);
});

test("the phone going to the background stops watching, and a tap opens the chat", () => {
  const fake = testLink();
  const { shelf } = testShelf();
  const device = testPhone(shelf);
  const notices = noticesStore(fake.link, device.phone);
  const leave = notices.subscribe(() => {});
  notices.onChat(true);
  expect(notices.snapshot()).toBe(true);

  device.state("background");
  expect(notices.snapshot()).toBe(false);
  device.state("active");
  expect(notices.snapshot()).toBe(true);
  device.tap();
  expect(device.chats()).toBe(1);

  leave();
  expect(device.listening()).toBe(false);
});

test("a phone away from the screen leaves notices to push, and one that is no longer paired stops staying", () => {
  const fake = testLink();
  const { shelf, shown } = testShelf();
  const device = testPhone(shelf);
  const notices = noticesStore(fake.link, device.phone);
  notices.subscribe(() => {});

  device.state("background");
  fake.send({ kind: "notice", preview: REPLY });
  expect(shown).toEqual([]);
  expect(fake.said.at(-1)).toBe("notices:false:none");

  device.unpair();
  expect(device.left()).toBe(1);
});

test("an Android phone in the background asks whether its service still runs, and keeps showing lines", () => {
  const fake = testLink();
  const { shelf, shown } = testShelf();
  const device = testPhone(shelf);
  const asked: boolean[] = [];
  const notices = noticesStore(fake.link, {
    ...device.phone,
    stays(front) {
      asked.push(front);
      return true;
    },
  });
  notices.subscribe(() => {});

  device.state("background");
  fake.send({ kind: "notice", preview: REPLY });

  expect(asked).toEqual([true, false]);
  expect(fake.said.at(-1)).toBe("notices:true:none");
  expect(shown).toEqual(["show:reply:다 했어요"]);
});

test("tapping a topic-tagged notification opens that topic, and default tags open the default conversation", () => {
  const fake = testLink();
  const device = testPhone(testShelf().shelf);
  const notices = noticesStore(fake.link, device.phone);
  notices.subscribe(() => {});

  device.tap("topic:work:reply");
  device.tap("topic:life:ask:7");
  device.tap("reply");
  device.tap("topic::reply");

  expect(device.openedTopics).toEqual(["work", "life", null, null]);
});
