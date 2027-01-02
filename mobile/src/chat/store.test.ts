import { expect, test } from "bun:test";
import {
  CARRIED_MOST,
  type Ask,
  type Came,
  type Carried,
  type Line,
  type Link,
  type LinkEvent,
  type Quote,
} from "../link/link";
import { quietLink } from "../link/quiet";
import { fakeLink } from "../link/fake";
import { dayName } from "./days";
import { going } from "./jobs";
import {
  activeTopicName,
  chatStore,
  hasOtherUnreadTopic,
  roomKey,
  type ChatStore,
  type Draft,
  soughtNext,
  waitingIds,
} from "./store";

function line(id: string, speaker: Line["speaker"], text: string): Line {
  return {
    id,
    speaker,
    origin: null,
    text,
    files: [],
    blocks: [],
    at: Number(id),
    quote: null,
  };
}

function recordingLink() {
  const said: [string, Quote | null][] = [];
  const saidTopics: (string | null | undefined)[] = [];
  const names: string[] = [];
  const carried: (readonly Carried[])[] = [];
  const decided: [number, boolean][] = [];
  const retried: true[] = [];
  const retriedTopics: (string | null | undefined)[] = [];
  const stoppedJobs: string[] = [];
  const filled: [number, Readonly<Record<string, string>> | null][] = [];
  const openedTopics: (string | null)[] = [];
  const addedTopics: string[] = [];
  const removedTopics: string[] = [];
  const instructed: (readonly [string | null, string, string])[] = [];
  const arrangedTopics: (readonly string[])[] = [];
  let receiver: ((event: LinkEvent) => void) | null = null;
  let opened = 0;
  const { link } = quietLink({
    open(receive) {
      opened += 1;
      receiver = receive;
      return () => {
        receiver = null;
      };
    },
    say(text, quote, files, id, topic) {
      said.push([text, quote]);
      saidTopics.push(topic);
      carried.push(files);
      names.push(id);
      return true;
    },
    decide(id, ok) {
      decided.push([id, ok]);
      return true;
    },
    retry(topic) {
      retried.push(true);
      retriedTopics.push(topic);
      return true;
    },
    stopJob(id) {
      stoppedJobs.push(id);
      return true;
    },
    answerForm(id, values) {
      filled.push([id, values]);
      return true;
    },
    openTopic(topic) {
      openedTopics.push(topic);
      return true;
    },
    addTopic(name) {
      addedTopics.push(name);
      return true;
    },
    removeTopic(id) {
      removedTopics.push(id);
      return true;
    },
    instructTopic(id, before, instructions) {
      instructed.push([id, before, instructions]);
      return true;
    },
    arrangeTopics(ids) {
      arrangedTopics.push(ids);
      return true;
    },
    close() {
      receiver = null;
    },
  });
  return {
    link,
    said,
    saidTopics,
    names,
    carried,
    decided,
    retried,
    retriedTopics,
    stoppedJobs,
    filled,
    openedTopics,
    addedTopics,
    removedTopics,
    instructed,
    arrangedTopics,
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
    changeSkill: () => false,
    memory: () => false,
    fact: () => false,
    forgetFact: () => false,
    splitFact: () => false,
    splitAlias: () => false,
    splitGroupName: () => false,
    leaveGroup: () => false,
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
    connectorLogin: () => false,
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
    close: () => {},
  });
  store.reply(line("1", "owner", "hi"));
  expect(store.say("again")).toBe(false);
  expect(store.snapshot().replying?.id).toBe("1");
});

test("a picture is looked at among the ones it came with, no further than the first and the last", () => {
  const store = chatStore(recordingLink().link);
  const pictures = ["a", "b", "c"].map((id) => ({
    id,
    name: `${id}.png`,
    uri: `blob:${id}`,
  }));
  store.look(pictures, "missing");
  expect(store.snapshot().looked).toBeNull();
  store.look(pictures, "b");
  expect(store.snapshot().looked).toEqual({ pictures, at: 1 });
  store.lookBeside(1);
  store.lookBeside(1);
  expect(store.snapshot().looked?.at).toBe(2);
  store.lookBeside(-5);
  expect(store.snapshot().looked?.at).toBe(0);
  store.lookAway();
  expect(store.snapshot().looked).toBeNull();
});

test("holding a line opens its menu, and replying or letting go closes it", () => {
  const store = chatStore(recordingLink().link);
  const held = line("1", "owner", "hi");
  const frame = { x: 1, y: 2, width: 3, height: 4 };
  const holding = { line: held, frame, touch: { x: 2, y: 3 }, room: frame };
  store.hold(holding);
  expect(store.snapshot().held).toEqual(holding);
  store.letGo();
  expect(store.snapshot().held).toBeNull();
  store.hold(holding);
  store.reply(held);
  expect(store.snapshot().held).toBeNull();
  expect(store.snapshot().replying).toBe(held);
  store.stopReplying();
  expect(store.snapshot().replying).toBeNull();
});

test("a press that ends a hold does not open the picture under it", () => {
  let dismissed = 0;
  const store = chatStore(
    recordingLink().link,
    undefined,
    undefined,
    null,
    () => {
      dismissed += 1;
    },
  );
  const held = line("1", "owner", "hi");
  const frame = { x: 1, y: 2, width: 3, height: 4 };
  const holding = { line: held, frame, touch: { x: 2, y: 3 }, room: frame };
  const pictures = [{ id: "a", name: "a.png", uri: "blob:a" }];
  store.hold(holding);
  store.look(pictures, "a");
  expect(store.snapshot().looked).toBeNull();
  expect(store.snapshot().held).toEqual(holding);
  expect(dismissed).toBe(0);
  store.letGo();
  store.look(pictures, "missing");
  expect(dismissed).toBe(0);
  store.look(pictures, "a");
  expect(store.snapshot().looked).toEqual({ pictures, at: 0 });
  expect(dismissed).toBe(1);
});

test("the phone's back button closes the picture or the menu, and is left alone otherwise", () => {
  const handles: (() => boolean)[] = [];
  let removed = false;
  const store = chatStore(recordingLink().link, undefined, undefined, {
    addEventListener(_kind, heard) {
      handles.push(heard);
      return {
        remove() {
          removed = true;
        },
      };
    },
  });
  const stop = store.subscribe(() => {});
  const back = () => handles[0]?.() ?? false;
  expect(back()).toBe(false);
  store.look([{ id: "a", name: "a.png", uri: "blob:a" }], "a");
  expect(back()).toBe(true);
  expect(store.snapshot().looked).toBeNull();
  const held = line("1", "owner", "hi");
  const frame = { x: 1, y: 2, width: 3, height: 4 };
  store.hold({ line: held, frame, touch: { x: 2, y: 3 }, room: frame });
  expect(back()).toBe(true);
  expect(store.snapshot().held).toBeNull();
  stop();
  expect(removed).toBe(true);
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
  fake.send({ kind: "live", at: null });
  expect(store.snapshot()).toMatchObject({
    lines: [hi],
    replying: hi,
    held: null,
    working: false,
  });
});

test("what shows stays until the PC has sent everything again, then changes once", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  const seen: (readonly string[])[] = [];
  store.subscribe(() => {
    seen.push(store.snapshot().items.map((item) => item.id));
  });
  fake.send({ kind: "line", line: line("1", "owner", "hi") });
  fake.send({ kind: "line", line: line("2", "assistant", "hi?") });
  seen.length = 0;
  fake.send({ kind: "again" });
  fake.send({ kind: "line", line: line("1", "owner", "hi") });
  fake.send({ kind: "line", line: line("2", "assistant", "hi?") });
  fake.send({ kind: "line", line: line("3", "owner", "bye") });
  expect(store.snapshot().items.map((item) => item.id)).toEqual(["1", "2"]);
  fake.send({ kind: "live", at: null });
  expect(seen).toEqual([["1", "2", "3"]]);
});

test("the record counts up when the PC's whole record changes what shows, not when it sends the same or a line arrives", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  store.subscribe(() => {});
  fake.send({ kind: "again" });
  fake.send({ kind: "line", line: line("1", "owner", "hi") });
  fake.send({ kind: "live", at: null });
  const first = store.snapshot().record;
  fake.send({ kind: "line", line: line("2", "assistant", "hi?") });
  expect(store.snapshot().record).toBe(first);
  fake.send({ kind: "again" });
  fake.send({ kind: "line", line: line("1", "owner", "hi") });
  fake.send({ kind: "line", line: line("2", "assistant", "hi?") });
  fake.send({ kind: "live", at: null });
  expect(store.snapshot().record).toBe(first);
  fake.send({ kind: "again" });
  fake.send({ kind: "line", line: line("1", "owner", "hi") });
  fake.send({ kind: "line", line: line("2", "assistant", "hi?") });
  fake.send({ kind: "line", line: line("3", "owner", "bye") });
  expect(store.snapshot().record).toBe(first);
  fake.send({ kind: "live", at: null });
  expect(store.snapshot().record).toBe(first + 1);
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
  expect(store.snapshot().working).toBe(true);
  fake.send({ kind: "live", at: null });
  expect(store.snapshot().working).toBe(false);
  stop();
});

test("dotori at work shows on while other pages hear from the PC, and ends when the link closes", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  const stop = store.subscribe(() => {});
  fake.send({ kind: "live", at: null });
  fake.send({ kind: "working", busy: true });
  fake.send({ kind: "screenDown" });
  fake.send({ kind: "noticesGone" });
  expect(store.snapshot().working).toBe(true);
  fake.send({ kind: "closed" });
  expect(store.snapshot().working).toBe(false);
  stop();
});

function answerOf(store: ChatStore, at: number) {
  const card = store.snapshot().cards[at];
  return card?.kind === "ask" ? card.answer : null;
}

function ask(id: number, answerable = true): Ask {
  return {
    id,
    title: "이 작업을 실행할까요?",
    settled: "작업 실행",
    rows: [{ id: "0:도구", label: "도구", value: "mail send", code: false }],
    cut: false,
    answerable,
    pc: null,
  };
}

test("a card stands where it was asked among the lines", () => {
  const { link, send } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "line", line: line("1", "owner", "send it") });
  send({ kind: "ask", ask: ask(7) });
  send({ kind: "ask", ask: ask(7) });
  send({ kind: "line", line: line("2", "assistant", "sent") });

  expect(store.snapshot().items.map((item) => item.id)).toEqual([
    "1",
    "ask-7",
    "2",
  ]);
  unsubscribe();
});

test("the owner answers a card once, and the PC's word settles it", () => {
  const { link, send, decided } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "ask", ask: ask(7) });
  store.decide(7, true);
  store.decide(7, false);
  expect(decided).toEqual([[7, true]]);
  expect(answerOf(store, 0)).toBe("sent");

  send({ kind: "decided", id: 7, ok: true });
  expect(answerOf(store, 0)).toBe("allowed");
  send({ kind: "lapsed", id: 7 });
  expect(answerOf(store, 0)).toBe("allowed");
  send({ kind: "ran", id: 7, came: null });
  expect(answerOf(store, 0)).toBe("done");
  unsubscribe();
});

test("an allowed card keeps what came of it, as the PC words it", () => {
  const { link, send } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  const came: Came = {
    note: null,
    said: "",
    body: [],
    outputs: [{ id: "0:결과", label: "결과", text: "dotori" }],
  };
  send({ kind: "ask", ask: ask(7) });
  send({ kind: "decided", id: 7, ok: true });
  send({ kind: "ran", id: 7, came });
  const [card] = store.snapshot().cards;
  expect(card?.kind === "ask" ? card.came : null).toEqual(came);
  unsubscribe();
});

test("a card answered elsewhere, or too late, shows how it ended", () => {
  const { link, send, decided } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "ask", ask: ask(1) });
  send({ kind: "ask", ask: ask(2) });
  send({ kind: "ask", ask: ask(3, false) });
  send({ kind: "decided", id: 1, ok: false });
  send({ kind: "lapsed", id: 2 });
  store.decide(2, true);
  store.decide(3, true);

  expect(decided).toEqual([]);
  expect([0, 1, 2].map((at) => answerOf(store, at))).toEqual([
    "declined",
    "lapsed",
    "waiting",
  ]);
  send({ kind: "again" });
  send({ kind: "live", at: null });
  expect(store.snapshot().items).toEqual([]);
  unsubscribe();
});

test("only the newest failure is tried again, once, until the PC takes it", () => {
  const { link, send, retried } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "failed", failure: "busy", detail: "529" });
  send({ kind: "line", line: line("1", "owner", "hi") });
  store.retry("failed--1");
  expect(retried).toEqual([]);

  send({ kind: "failed", failure: "busy", detail: "529" });
  store.retry("failed--1");
  store.retry("failed-1-1");
  store.retry("failed-1-1");
  expect(retried).toEqual([true]);
  const tried = () =>
    store
      .snapshot()
      .cards.map((card) => (card.kind === "failed" ? card.tried : null));
  expect(tried()).toEqual(["no", "sent"]);
  send({ kind: "retried" });
  expect(tried()).toEqual(["yes", "yes"]);
  expect(store.snapshot().items.map((item) => item.id)).toEqual([
    "failed--1",
    "1",
    "failed-1-1",
  ]);
  unsubscribe();
});

test("a key the model server refused is not tried again from the phone", () => {
  const { link, send, retried } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "failed", failure: "key", detail: "" });
  store.retry("failed--1");
  expect(retried).toEqual([]);
  unsubscribe();
});

function picked(id: string, size: number): Draft {
  return { id, name: `${id}.png`, data: "aGk=", size, image: true, uri: id };
}

test("picked files wait in the composer and go with the next words", () => {
  const { link, said, carried } = recordingLink();
  const store = chatStore(link);
  store.attach([picked("a", 2), picked("b", 2)]);
  store.attach([picked("a", 2)]);
  store.detach("b");
  expect(store.snapshot().drafts.map((draft) => draft.id)).toEqual(["a"]);

  expect(store.say("  ")).toBe(true);
  expect(said).toEqual([["", null]]);
  expect(carried).toEqual([[{ id: "a", name: "a.png", data: "aGk=" }]]);
  expect(store.snapshot().drafts).toEqual([]);
  expect(store.say("")).toBe(false);
});

test("a sent picture is shown under the path the PC kept it at", () => {
  const { link, carried, send } = recordingLink();
  const store = chatStore(link);
  store.subscribe(() => undefined);
  const photo = (id: string): Draft => ({
    ...picked(id, 2),
    name: "Sea View.JPG",
  });
  store.attach([photo("first")]);
  expect(store.say("")).toBe(true);
  store.attach([
    photo("second"),
    { ...picked("notes", 2), name: "notes.txt", image: false },
    photo("third"),
  ]);
  expect(store.say("")).toBe(true);
  expect(carried.map((files) => files.map((file) => file.id))).toEqual([
    ["first"],
    ["second", "notes", "third"],
  ]);
  expect(store.snapshot().pictures.size).toBe(0);

  send({
    kind: "kept",
    files: [
      { id: "second", path: "/work/attachments/Sea_View-2.jpg" },
      { id: "notes", path: "/work/attachments/notes.txt" },
    ],
  });
  send({
    kind: "kept",
    files: [{ id: "first", path: "/work/attachments/Sea_View.jpg" }],
  });
  send({
    kind: "kept",
    files: [{ id: "second", path: "/work/attachments/again.jpg" }],
  });

  expect([...store.snapshot().pictures]).toEqual([
    ["/work/attachments/Sea_View-2.jpg", "second"],
    ["/work/attachments/Sea_View.jpg", "first"],
  ]);
});

test("pictures whose answer a closed link lost are dropped", () => {
  const { link, send } = recordingLink();
  const store = chatStore(link);
  store.subscribe(() => undefined);
  store.attach([picked("lost", 2)]);
  expect(store.say("")).toBe(true);
  send({ kind: "closed" });

  send({ kind: "kept", files: [{ id: "lost", path: "/work/lost.png" }] });

  expect(store.snapshot().pictures.size).toBe(0);
});

test("files past what one message carries are not taken", () => {
  const { link } = recordingLink();
  const store = chatStore(link);
  store.attach([picked("a", CARRIED_MOST - 1)]);
  store.attach([picked("b", 2)]);
  expect(store.snapshot().drafts.map((draft) => draft.id)).toEqual(["a"]);
  expect(store.snapshot().tooLarge).toBe(true);
  store.detach("a");
  expect(store.snapshot().tooLarge).toBe(false);
});

test("a form card is answered once and closes as the PC says", () => {
  const { link, send, filled } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  const form = {
    id: 4,
    title: "t",
    lines: [],
    fields: [{ id: "value", label: "v", hidden: true }],
    keep: "k",
    later: "l",
    onPc: false,
  };
  send({ kind: "form", form });
  expect(store.snapshot().waitsOnOwner).toBe(true);
  store.answerForm(4, { value: "secret" });
  store.answerForm(4, null);
  expect(filled).toEqual([[4, { value: "secret" }]]);
  send({ kind: "formClosed", id: 4, said: "kept" });
  const card = store.snapshot().cards[0];
  expect(card?.kind === "form" ? card.said : null).toBe("kept");
  expect(store.snapshot().waitsOnOwner).toBe(false);
  send({ kind: "form", form: { ...form, id: 5, onPc: true } });
  store.answerForm(5, { value: "x" });
  store.answerForm(5, null);
  expect(filled).toEqual([
    [4, { value: "secret" }],
    [5, null],
  ]);
  unsubscribe();
});

test("a form answer the link could not send says so, and the card still waits", () => {
  const fake = recordingLink();
  const store = chatStore({ ...fake.link, answerForm: () => false });
  const unsubscribe = store.subscribe(() => {});
  fake.send({
    kind: "form",
    form: {
      id: 6,
      title: "t",
      lines: [],
      fields: [{ id: "value", label: "v", hidden: false }],
      keep: "k",
      later: "l",
      onPc: false,
    },
  });

  expect(store.answerForm(6, { value: "typed" })).toBe(false);

  const card = store.snapshot().cards[0];
  expect(card?.kind === "form" ? card.sent : null).toBe(false);
  unsubscribe();
});

test("lines from other chat apps sit in order with the room each was said in", () => {
  const { link, send } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  const origin = { channel: "slack", place: "C1", alsoTo: null };
  send({ kind: "line", line: line("1", "owner", "before") });
  send({ kind: "line", line: { ...line("2", "owner", "hi"), origin } });
  send({
    kind: "named",
    channel: "slack",
    place: "C1",
    room: { kind: "direct" },
  });
  const { items, rooms } = store.snapshot();
  expect(items.map((item) => item.id)).toEqual(["1", "2"]);
  expect(rooms.get(roomKey("slack", "C1"))).toEqual({ kind: "direct" });
  expect(rooms.has(roomKey("slack", "C2"))).toBe(false);
  unsubscribe();
});

test("each jump to a quoted line is a new glow, even to the same line", () => {
  const first = soughtNext(null, "a");
  const again = soughtNext(first, "a");
  const other = soughtNext(again, "b");
  expect(first.line).toBe("a");
  expect(again.line).toBe("a");
  expect(again.id).not.toBe(first.id);
  expect(other.line).toBe("b");
  expect(new Set([first.id, again.id, other.id]).size).toBe(3);
});

test("a jump's glow is dropped once it has played, so a row drawn again does not glow", async () => {
  const store = chatStore(fakeLink(), () => new Date(), 20);
  store.seek("a");
  expect(store.snapshot().sought?.line).toBe("a");
  await Bun.sleep(40);
  expect(store.snapshot().sought).toBe(null);
});

test("a new jump keeps its own glow when an earlier one runs out", async () => {
  const store = chatStore(fakeLink(), () => new Date(), 30);
  store.seek("a");
  await Bun.sleep(20);
  store.seek("b");
  await Bun.sleep(20);
  expect(store.snapshot().sought?.line).toBe("b");
  await Bun.sleep(30);
  expect(store.snapshot().sought).toBe(null);
});

const JOB = {
  ran: null,
  id: "j1",
  title: "Weekly weather",
  brief: "List the week by day.",
  at: 1,
  ended: null,
} as const;

test("a handed job stays one card where it was handed, as its news comes", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link, () => new Date(1000));
  const leave = store.subscribe(() => {});
  fake.send({ kind: "line", line: line("1", "owner", "hand it off") });
  fake.send({ kind: "working", busy: true });
  fake.send({ kind: "job", job: JOB });
  fake.send({
    kind: "jobNow",
    now: {
      ran: null,
      id: "j1",
      started: 500,
      steps: [],
      count: 0,
      ended: null,
    },
  });
  expect(store.snapshot().working).toBe(true);
  fake.send({ kind: "job", job: JOB });
  const jobs = store.snapshot().cards.filter((card) => card.kind === "job");
  expect(jobs.map((card) => [card.id, card.after])).toEqual([["job-j1", 1]]);
  expect(store.snapshot().jobs.get("j1")?.started).toBe(500);
  leave();
});

test("resuming a finished job updates the same card in place and drops the old end", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link, () => new Date(1000));
  const leave = store.subscribe(() => {});
  fake.send({ kind: "line", line: line("1", "owner", "hand it off") });
  fake.send({ kind: "job", job: JOB });
  fake.send({
    kind: "jobNow",
    now: {
      ran: null,
      id: "j1",
      started: 500,
      steps: [],
      count: 1,
      ended: { at: 900, finished: true },
    },
  });
  fake.send({
    kind: "job",
    job: {
      ran: null,
      id: "j1",
      title: "",
      brief: "Also check Sunday.",
      at: 1000,
      ended: null,
    },
  });
  const jobs = store.snapshot().cards.filter((card) => card.kind === "job");
  expect(jobs).toHaveLength(1);
  expect(jobs[0]?.after).toBe(1);
  expect(jobs[0]?.job.title).toBe(JOB.title);
  expect(jobs[0]?.job.at).toBe(JOB.at);
  expect(jobs[0]?.job.brief).toBe("Also check Sunday.");
  expect(store.snapshot().jobs.get("j1")).toBeUndefined();
  fake.send({
    kind: "jobNow",
    now: {
      ran: null,
      id: "j1",
      started: 1100,
      steps: [],
      count: 0,
      ended: { at: 1500, finished: true },
    },
  });
  fake.send({
    kind: "job",
    job: {
      ran: null,
      id: "j1",
      title: "",
      brief: "Late duplicate.",
      at: 1200,
      ended: null,
    },
  });
  expect(store.snapshot().jobs.get("j1")?.ended?.at).toBe(1500);
  fake.send({
    kind: "jobNow",
    now: {
      ran: null,
      id: "j1",
      started: 1600,
      steps: [],
      count: 0,
      ended: null,
    },
  });
  const snap = store.snapshot();
  const card = snap.cards.find((entry) => entry.kind === "job");
  expect(card?.kind).toBe("job");
  if (card?.kind === "job") {
    expect(going(card.job, snap.jobs.get("j1"), 2100).running).toBe(true);
  }
  leave();
});

test("the clock ticks only while a job runs and someone looks", async () => {
  const fake = recordingLink();
  let at = 0;
  const store = chatStore(fake.link, () => new Date((at += 1000)));
  const leave = store.subscribe(() => {});
  fake.send({ kind: "job", job: JOB });
  fake.send({
    kind: "jobNow",
    now: { ran: null, id: "j1", started: 0, steps: [], count: 0, ended: null },
  });
  const first = store.snapshot().clock;
  await Bun.sleep(1100);
  expect(store.snapshot().clock).toBeGreaterThan(first);
  fake.send({
    kind: "jobNow",
    now: {
      ran: null,
      id: "j1",
      started: 0,
      steps: [],
      count: 0,
      ended: { at: 9, finished: true },
    },
  });
  const ended = store.snapshot().clock;
  await Bun.sleep(1100);
  expect(store.snapshot().clock).toBe(ended);
  leave();
});

test("a running job is timed by the PC's clock when the phone's runs ahead", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link, () => new Date(900_000));
  const leave = store.subscribe(() => {});
  fake.send({ kind: "live", at: 600_000 });
  fake.send({ kind: "job", job: JOB });
  fake.send({
    kind: "jobNow",
    now: {
      ran: null,
      id: "j1",
      started: 590_000,
      steps: [],
      count: 0,
      ended: null,
    },
  });
  const { jobs, clock } = store.snapshot();
  expect(going(JOB, jobs.get("j1"), clock).took).toBe("0:10");
  leave();
});

test("words the PC never said it took are sent again under their name once the line is back", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  const leave = store.subscribe(() => {});
  fake.send({ kind: "live", at: 1 });
  store.say("taken at once");
  store.say("sent into a dead line");
  fake.send({ kind: "taken", id: fake.names[0] ?? "?" });
  fake.send({ kind: "again" });
  expect(fake.said).toHaveLength(2);
  fake.send({ kind: "live", at: 2 });
  expect(fake.said.map(([text]) => text)).toEqual([
    "taken at once",
    "sent into a dead line",
    "sent into a dead line",
  ]);
  expect(fake.names[2]).toBe(fake.names[1]);
  expect(fake.names[1]).not.toBe(fake.names[0]);
  fake.send({ kind: "taken", id: fake.names[1] ?? "?" });
  fake.send({ kind: "again" });
  fake.send({ kind: "live", at: 3 });
  expect(fake.said).toHaveLength(3);
  leave();
});

test("nothing is sent again to a PC that does not say what it took", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  const leave = store.subscribe(() => {});
  fake.send({ kind: "live", at: null });
  store.say("to a PC of before");
  fake.send({ kind: "again" });
  fake.send({ kind: "live", at: null });
  expect(fake.said).toHaveLength(1);
  leave();
});

test("a job opens in its sheet and closes", () => {
  const store = chatStore(recordingLink().link);
  store.openJob("j1");
  expect(store.snapshot().opened).toBe("j1");
  store.closeJob("j2");
  expect(store.snapshot().opened).toBe("j1");
  store.closeJob("j1");
  expect(store.snapshot().opened).toBeNull();
});

test("a long text opens on its own page and closes, also while the talk comes again", () => {
  const { link, send } = recordingLink();
  const store = chatStore(link);
  const leave = store.subscribe(() => {});
  const long = { title: "결과", text: "walnut", code: true };
  store.unfold(long);
  send({ kind: "again" });
  send({ kind: "live", at: null });
  expect(store.snapshot().unfolded).toEqual(long);
  store.fold();
  expect(store.snapshot().unfolded).toBeNull();
  leave();
});

test("a stop that a PC never answers brings the stop button back", async () => {
  const fake = recordingLink();
  const store = chatStore(
    fake.link,
    undefined,
    undefined,
    undefined,
    undefined,
    20,
  );
  const leave = store.subscribe(() => {});
  fake.send({
    kind: "job",
    job: {
      id: "j1",
      title: "Audit",
      brief: "Check",
      at: 10,
      ended: null,
      ran: null,
    },
  });

  store.stopJob("j1");
  expect(store.snapshot().stoppingJobs.has("j1")).toBe(true);
  await Bun.sleep(60);
  expect(store.snapshot().stoppingJobs.has("j1")).toBe(false);
  leave();
});

test("a job being stopped is still being stopped after the conversations swap", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  const leave = store.subscribe(() => {});
  const job = {
    id: "j1",
    title: "Audit",
    brief: "Check",
    at: 10,
    ended: null,
    ran: null,
  };
  fake.send({ kind: "live", at: null });
  fake.send({ kind: "job", job });
  store.stopJob("j1");

  fake.send({ kind: "recalling" });
  fake.send({ kind: "job", job });
  fake.send({ kind: "recalled" });
  expect(store.snapshot().stoppingJobs.has("j1")).toBe(true);
  store.stopJob("j1");
  expect(fake.stoppedJobs).toEqual(["j1"]);

  fake.send({ kind: "jobStopFailed", id: "j1" });
  leave();
});

test("stopping a job sends once, marks stopping, and clears once stopped", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  const leave = store.subscribe(() => {});
  fake.send({ kind: "live", at: null });
  fake.send({
    kind: "job",
    job: {
      id: "j1",
      title: "Audit",
      brief: "Check",
      at: 10,
      ended: null,
      ran: null,
    },
  });
  fake.send({
    kind: "jobNow",
    now: { ran: null, id: "j1", started: 20, steps: [], count: 0, ended: null },
  });

  store.stopJob("j1");
  store.stopJob("j1");
  expect(fake.stoppedJobs).toEqual(["j1"]);
  expect(store.snapshot().stoppingJobs.has("j1")).toBe(true);

  fake.send({ kind: "jobStopFailed", id: "j1" });
  expect(store.snapshot().stoppingJobs.has("j1")).toBe(false);

  store.stopJob("j1");
  expect(fake.stoppedJobs).toEqual(["j1", "j1"]);
  expect(store.snapshot().stoppingJobs.has("j1")).toBe(true);

  fake.send({
    kind: "jobNow",
    now: {
      ran: null,
      id: "j1",
      started: 20,
      steps: [],
      count: 0,
      ended: { at: 30, finished: false, stopped: true },
    },
  });
  expect(store.snapshot().stoppingJobs.has("j1")).toBe(false);
  expect(store.snapshot().jobs.get("j1")?.ended).toEqual({
    at: 30,
    finished: false,
    stopped: true,
  });
  leave();
});

test("a backlog shows in one change once the PC says it is live, and later lines one by one", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  let heard = 0;
  store.subscribe(() => {
    heard += 1;
  });
  fake.send({ kind: "again" });
  const before = heard;
  for (const n of [1, 2, 3, 4, 5]) {
    fake.send({ kind: "line", line: line(String(n), "owner", `line ${n}`) });
  }
  fake.send({ kind: "working", busy: true });
  expect(heard).toBe(before);
  expect(store.snapshot().lines).toEqual([]);
  fake.send({ kind: "live", at: null });
  expect(heard).toBe(before + 1);
  expect(store.snapshot().items.map((item) => item.id)).toEqual([
    "1",
    "2",
    "3",
    "4",
    "5",
  ]);
  expect(store.snapshot().working).toBe(true);
  fake.send({ kind: "line", line: line("6", "assistant", "line 6") });
  expect(heard).toBe(before + 2);
  expect(store.snapshot().lines).toHaveLength(6);
});

test("a backlog sent again replaces the lines shown before it in one change", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  let heard = 0;
  store.subscribe(() => {
    heard += 1;
  });
  fake.send({ kind: "line", line: line("1", "owner", "old") });
  fake.send({ kind: "again" });
  const cleared = heard;
  fake.send({ kind: "line", line: line("1", "owner", "new") });
  fake.send({ kind: "live", at: null });
  expect(heard).toBe(cleared + 1);
  expect(store.snapshot().lines.map((said) => said.text)).toEqual(["new"]);
});

test("topics switch, carry the active topic on say and retry, and track unread on other topics", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link);
  store.subscribe(() => {});

  fake.send({
    kind: "topics",
    list: [
      {
        id: "work",
        name: "업무",
        preview: "확인했어요",
        lastAt: 100,
        unread: true,
        instructions: "",
      },
      {
        id: "life",
        name: "생활",
        preview: null,
        lastAt: 50,
        unread: false,
        instructions: "",
      },
    ],
    defaultUnread: false,
  });

  expect(
    activeTopicName(store.snapshot().topic, store.snapshot().topics),
  ).toBeNull();
  expect(
    hasOtherUnreadTopic(
      store.snapshot().topic,
      store.snapshot().topics,
      store.snapshot().defaultUnread,
    ),
  ).toBe(true);

  fake.send({ kind: "again" });
  fake.send({ kind: "line", line: line("1", "assistant", "기본 대화") });
  fake.send({ kind: "live", at: null });
  const recordBefore = store.snapshot().record;

  store.openTopic("work");
  expect(fake.openedTopics).toEqual(["work"]);

  fake.send({ kind: "again" });
  fake.send({ kind: "topic", topic: "work" });
  fake.send({ kind: "line", line: line("1", "assistant", "업무 대화") });
  fake.send({ kind: "live", at: null });

  expect(store.snapshot().record).toBe(recordBefore + 1);
  expect(store.snapshot().topic).toBe("work");
  expect(activeTopicName(store.snapshot().topic, store.snapshot().topics)).toBe(
    "업무",
  );
  expect(
    hasOtherUnreadTopic(
      store.snapshot().topic,
      store.snapshot().topics,
      store.snapshot().defaultUnread,
    ),
  ).toBe(false);

  fake.send({
    kind: "topics",
    list: [
      {
        id: "work",
        name: "업무",
        preview: "보고서",
        lastAt: 100,
        unread: false,
        instructions: "",
      },
      {
        id: "home",
        name: "집",
        preview: null,
        lastAt: null,
        unread: false,
        instructions: "",
      },
    ],
    defaultUnread: true,
  });
  expect(
    hasOtherUnreadTopic(
      store.snapshot().topic,
      store.snapshot().topics,
      store.snapshot().defaultUnread,
    ),
  ).toBe(true);

  expect(store.say("보고서 정리해 줘")).toBe(true);
  expect(fake.saidTopics).toEqual(["work"]);

  fake.send({
    kind: "failed",
    failure: "other",
    detail: "err",
  });
  store.retry("failed-1-1");
  expect(fake.retriedTopics).toEqual(["work"]);

  store.reply(line("1", "assistant", "업무 대화"));
  expect(store.snapshot().replying).not.toBeNull();
  expect(store.addTopic("   ")).toBe(false);
  expect(store.addTopic("가".repeat(61))).toBe(false);
  expect(store.addTopic("  여행  ")).toBe(true);
  expect(fake.addedTopics).toEqual(["여행"]);
  expect(store.snapshot().replying).toBeNull();

  store.removeTopic("work");
  expect(fake.removedTopics).toEqual(["work"]);

  store.arrangeTopics(["life", "work"]);
  expect(fake.arrangedTopics).toEqual([]);
  fake.send({
    kind: "topics",
    list: ["new", "work", "life"].map((id) => ({
      id,
      name: id,
      preview: null,
      lastAt: null,
      unread: false,
      instructions: "",
    })),
    defaultUnread: false,
    arranges: true,
  });
  store.arrangeTopics(["life", "work"]);
  expect(fake.arrangedTopics).toEqual([["life", "work"]]);
  expect(store.snapshot().topics.map((topic) => topic.id)).toEqual([
    "new",
    "life",
    "work",
  ]);

  expect(store.instructTopic("work", "", "짧게 답해 줘")).toBe(false);
  fake.send({
    kind: "topics",
    list: store.snapshot().topics,
    defaultUnread: false,
    instructs: true,
    defaultInstructions: "존댓말로",
  });
  expect(store.snapshot().defaultInstructions).toBe("존댓말로");
  expect(store.instructTopic(null, "존댓말로", "반말로")).toBe(true);
  expect(store.instructTopic("work", "", "가".repeat(2001))).toBe(false);
  expect(store.instructTopic("work", "", " 짧게 답해 줘\n")).toBe(true);
  expect(store.instructTopic("work", "짧게 답해 줘", "")).toBe(true);
  expect(fake.instructed).toEqual([
    [null, "존댓말로", "반말로"],
    ["work", "", "짧게 답해 줘"],
    ["work", "짧게 답해 줘", ""],
  ]);

  store.reply(line("1", "assistant", "업무 대화"));
  fake.send({
    kind: "topics",
    list: [
      {
        id: "home",
        name: "집",
        preview: null,
        lastAt: null,
        unread: false,
        instructions: "",
      },
    ],
    defaultUnread: false,
  });
  fake.send({ kind: "again" });
  fake.send({ kind: "topic", topic: null });
  fake.send({ kind: "live", at: null });
  expect(store.snapshot().topic).toBeNull();
  expect(store.snapshot().replying).toBeNull();
  expect(store.snapshot().topics).toHaveLength(1);
});

function keepingLink(kept: ReadonlyMap<string | null, readonly LinkEvent[]>) {
  const fake = recordingLink();
  const pc = { connected: true };
  const link: Link = {
    ...fake.link,
    recall(topic) {
      const said = kept.get(topic);
      if (said === undefined) {
        return false;
      }
      fake.send({ kind: "recalling" });
      fake.send({ kind: "topic", topic });
      for (const event of said) {
        fake.send(event);
      }
      fake.send({ kind: "recalled" });
      return true;
    },
    openTopic: (topic) => pc.connected && fake.link.openTopic(topic),
  };
  function replays(topic: string | null, said: readonly LinkEvent[]) {
    fake.send({ kind: "again" });
    fake.send({ kind: "topic", topic });
    for (const event of said) {
      fake.send(event);
    }
    fake.send({ kind: "live", at: null });
  }
  return { ...fake, link, pc, replays };
}

function lineEvents(...ids: readonly string[]): LinkEvent[] {
  return ids.map((id) => ({ kind: "line", line: line(id, "owner", id) }));
}

function shown(store: ChatStore) {
  const { topic, items, leaving } = store.snapshot();
  return {
    topic,
    items: items.map((item) => item.id),
    leaving: leaving?.items.map((item) => item.id) ?? null,
  };
}

test("a channel opened first keeps the one shown until its own words have come and are placed", () => {
  const { link, replays } = keepingLink(new Map());
  const store = chatStore(link);
  store.subscribe(() => {});
  replays(null, lineEvents("a", "b"));
  store.arrived(store.snapshot().id);
  const first = store.snapshot().id;

  expect(store.openTopic("work")).toBe(true);
  expect(shown(store)).toEqual({
    topic: null,
    items: ["a", "b"],
    leaving: null,
  });
  replays("work", lineEvents("w"));
  expect(shown(store)).toEqual({
    topic: "work",
    items: ["w"],
    leaving: ["a", "b"],
  });
  store.arrived(first);
  expect(store.snapshot().leaving).not.toBeNull();
  store.arrived(store.snapshot().id);
  expect(store.snapshot().leaving).toBeNull();
});

test("a channel seen before shows at once, and what came since joins it in place", () => {
  const { link, replays } = keepingLink(
    new Map([["work", lineEvents("w1", "w2")]]),
  );
  const store = chatStore(link);
  store.subscribe(() => {});
  replays(null, lineEvents("a"));
  store.openTopic("work");
  expect(shown(store).items).toEqual(["w1", "w2"]);
  const { id } = store.snapshot();
  store.arrived(id);
  replays("work", lineEvents("w0", "w1", "w2", "w3"));
  expect(store.snapshot().id).toBe(id);
  expect(shown(store)).toEqual({
    topic: "work",
    items: ["w0", "w1", "w2", "w3"],
    leaving: null,
  });
});

test("a record with nothing of what is shown takes its place as a new conversation", () => {
  const { link, replays } = keepingLink(new Map());
  const store = chatStore(link);
  store.subscribe(() => {});
  replays(null, lineEvents("a"));
  store.arrived(store.snapshot().id);
  replays(null, lineEvents("x", "y"));
  expect(shown(store).leaving).toEqual(["a"]);
});

test("channels tapped one after another show the last one without passing back through the others", () => {
  const { link, replays, openedTopics } = keepingLink(
    new Map([
      ["work", lineEvents("w")],
      ["home", lineEvents("h")],
    ]),
  );
  const store = chatStore(link);
  store.subscribe(() => {});
  replays(null, lineEvents("a"));
  const topics: (string | null)[] = [];
  store.subscribe(() => topics.push(store.snapshot().topic));
  store.openTopic("work");
  store.openTopic("home");
  replays("work", lineEvents("w"));
  replays("home", lineEvents("h"));
  expect(openedTopics).toEqual(["work", "home"]);
  expect([...new Set(topics)]).toEqual(["work", "home"]);
  expect(topics.at(-1)).toBe("home");
});

test("the channel shown when the link dropped is asked for again, and the default one never shows between", () => {
  const { link, send, replays, openedTopics } = keepingLink(new Map());
  const store = chatStore(link);
  store.subscribe(() => {});
  replays("work", lineEvents("w"));
  send({ kind: "closed" });
  const topics: (string | null)[] = [];
  store.subscribe(() => topics.push(store.snapshot().topic));
  replays(null, lineEvents("a"));
  expect(openedTopics).toEqual(["work"]);
  replays("work", lineEvents("w", "w2"));
  expect(topics.filter((topic) => topic !== "work")).toEqual([]);
  expect(shown(store).items).toEqual(["w", "w2"]);
});

test("a channel taken away while the link was down gives way to the default one", () => {
  const { link, send, replays } = keepingLink(new Map());
  const store = chatStore(link);
  store.subscribe(() => {});
  replays("work", lineEvents("w"));
  send({ kind: "closed" });
  replays(null, lineEvents("a"));
  replays(null, lineEvents("a"));
  expect(shown(store).topic).toBeNull();
  expect(shown(store).items).toEqual(["a"]);
});

test("with no PC a kept channel opens and one never seen does not", () => {
  const { link, pc, replays, openedTopics } = keepingLink(
    new Map([["work", lineEvents("w")]]),
  );
  const store = chatStore(link);
  store.subscribe(() => {});
  replays(null, lineEvents("a"));
  pc.connected = false;
  expect(store.openTopic("home")).toBe(false);
  expect(shown(store).topic).toBeNull();
  expect(store.openTopic("work")).toBe(true);
  expect(shown(store).topic).toBe("work");

  pc.connected = true;
  replays(null, lineEvents("a"));
  expect(openedTopics).toEqual(["work"]);
  expect(shown(store).topic).toBe("work");
});

test("a kept card answers nothing until the PC has sent its record", () => {
  const { link, send, decided, retried, replays } = keepingLink(new Map());
  const store = chatStore(link);
  store.subscribe(() => {});
  send({ kind: "recalling" });
  send({ kind: "ask", ask: ask(1) });
  send({ kind: "failed", failure: "busy", detail: "" });
  send({ kind: "recalled" });
  expect(store.snapshot().items).toHaveLength(2);
  store.decide(1, true);
  store.retry("failed--1");
  expect(decided).toEqual([]);
  expect(retried).toEqual([]);

  replays(null, [{ kind: "ask", ask: ask(1) }]);
  store.decide(1, true);
  expect(decided).toEqual([[1, true]]);
});

test("waitsOnOwner watches only open ask and form cards after the last turn", () => {
  const { link, send } = recordingLink();
  const store = chatStore(link);
  const leave = store.subscribe(() => {});
  const form = {
    id: 40,
    title: "t",
    lines: [],
    fields: [{ id: "value", label: "v", hidden: false }],
    keep: "k",
    later: "l",
    onPc: false,
  };

  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "ask", ask: ask(10) });
  expect(store.snapshot().waitsOnOwner).toBe(true);

  send({ kind: "job", job: JOB });
  expect(store.snapshot().waitsOnOwner).toBe(true);

  send({ kind: "line", line: line("1", "owner", "moving on") });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "closed" });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "form", form });
  expect(store.snapshot().waitsOnOwner).toBe(true);

  send({ kind: "line", line: line("2", "assistant", "okay") });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "ask", ask: ask(11) });
  expect(store.snapshot().waitsOnOwner).toBe(true);

  send({ kind: "turn" });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "ask", ask: ask(12) });
  expect(store.snapshot().waitsOnOwner).toBe(true);

  send({ kind: "failed", failure: "busy", detail: "429" });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "ask", ask: ask(13) });
  expect(store.snapshot().waitsOnOwner).toBe(true);

  send({ kind: "retried" });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "ask", ask: ask(14) });
  expect(store.snapshot().waitsOnOwner).toBe(true);

  send({
    kind: "job",
    job: { ...JOB, ended: { at: 9_000, finished: true } },
  });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "ask", ask: ask(15) });
  expect(store.snapshot().waitsOnOwner).toBe(true);
  store.decide(15, true);
  expect(store.snapshot().waitsOnOwner).toBe(true);
  send({ kind: "decided", id: 15, ok: true });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "form", form: { ...form, id: 41 } });
  expect(store.snapshot().waitsOnOwner).toBe(true);
  store.answerForm(41, { value: "hi" });
  expect(store.snapshot().waitsOnOwner).toBe(true);
  send({ kind: "formClosed", id: 41, said: "saved" });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  leave();
});

test("waitsOnOwner reflects replayed turns and trailing cards across again/live", () => {
  const { link, send } = recordingLink();
  const store = chatStore(link);
  const leave = store.subscribe(() => {});

  send({ kind: "again" });
  send({ kind: "ask", ask: ask(20) });
  send({ kind: "line", line: line("1", "owner", "later") });
  send({ kind: "live", at: 1_000 });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "again" });
  send({ kind: "ask", ask: ask(21) });
  send({ kind: "turn" });
  send({ kind: "live", at: 1_000 });
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "again" });
  send({ kind: "line", line: line("1", "owner", "before") });
  send({ kind: "ask", ask: ask(22) });
  send({ kind: "live", at: 1_000 });
  expect(store.snapshot().waitsOnOwner).toBe(true);

  leave();
});

const WORK = { topic: "work", name: "업무" };

function fromWork(event: LinkEvent): LinkEvent {
  return { kind: "from", from: WORK, event };
}

test("a channel's words and card stand under its name once, and the card closes by its id", () => {
  const { link, send, decided } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "line", line: line("1", "owner", "hi") });
  send(fromWork({ kind: "line", line: line("2", "owner", "checked it") }));
  send(fromWork({ kind: "ask", ask: ask(7) }));

  const items = store.snapshot().items;
  expect(items.map((item) => [item.id, item.head?.name ?? null])).toEqual([
    ["1", null],
    ["2", "업무"],
    ["ask-7", null],
  ]);
  expect(store.snapshot().lines[1]?.speaker).toBe("assistant");
  expect(waitingIds(items)).toEqual(["ask-7"]);

  store.decide(7, true);
  expect(decided).toEqual([[7, true]]);
  send(fromWork({ kind: "decided", id: 7, ok: true }));
  expect(waitingIds(store.snapshot().items)).toEqual([]);
  unsubscribe();
});

test("a channel's card leaves this conversation's own work and failure alone", () => {
  const { link, send, retriedTopics } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "ask", ask: ask(1) });
  send(fromWork({ kind: "line", line: line("2", "assistant", "checked") }));
  expect(store.snapshot().waitsOnOwner).toBe(true);
  send({ kind: "decided", id: 1, ok: true });
  send(fromWork({ kind: "ask", ask: ask(7) }));
  expect(store.snapshot().waitsOnOwner).toBe(false);

  send({ kind: "failed", failure: "busy", detail: "" });
  send(fromWork({ kind: "failed", failure: "busy", detail: "" }));
  store.retry("failed-2-1");
  store.retry("failed-2-2");
  expect(retriedTopics).toEqual([null, "work"]);
  send(fromWork({ kind: "retried" }));
  expect(
    store
      .snapshot()
      .cards.flatMap((card) => (card.kind === "failed" ? [card.tried] : [])),
  ).toEqual(["sent", "yes"]);
  unsubscribe();
});

test("a job card keeps what ran it when the job comes again without it", () => {
  const fake = recordingLink();
  const store = chatStore(fake.link, () => new Date(1000));
  const leave = store.subscribe(() => {});
  const ran = { pc: "work", agent: "codex", provider: "Codex", model: null };
  fake.send({ kind: "job", job: { ...JOB, ran } });
  fake.send({ kind: "job", job: JOB });
  const jobs = store.snapshot().cards.filter((card) => card.kind === "job");
  expect(jobs.map((card) => card.job.ran)).toEqual([ran]);
  leave();
});

test("what came of a card stands where it was told, in place of the card", () => {
  const { link, send } = recordingLink();
  const store = chatStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({
    kind: "form",
    form: {
      id: 7,
      title: "t",
      lines: [],
      fields: [],
      keep: "k",
      later: "l",
      onPc: false,
    },
  });
  const outcome = { said: "kept", under: "", card: 7, connector: true };
  send({ kind: "outcome", outcome });
  send({ kind: "outcome", outcome: { ...outcome, said: "yes", card: null } });
  send({ kind: "outcome", outcome: { ...outcome, said: "no", card: null } });
  const { cards, waitsOnOwner } = store.snapshot();
  expect(
    cards.map((card) => (card.kind === "settled" ? card.outcome.said : null)),
  ).toEqual(["kept", "yes", "no"]);
  expect(new Set(cards.map((card) => card.id)).size).toBe(3);
  expect(waitsOnOwner).toBe(false);
  unsubscribe();
});

function listed(...ids: readonly string[]): LinkEvent {
  return {
    kind: "topics",
    list: ids.map((id) => ({
      id,
      name: id,
      preview: null,
      lastAt: null,
      unread: false,
      instructions: "",
    })),
    defaultUnread: false,
  };
}

function keepingStore(link: Link, keeps = 2): ChatStore {
  const store = chatStore(link, undefined, undefined, null, () => {}, 0, keeps);
  store.subscribe(() => {});
  return store;
}

function visit(
  store: ChatStore,
  replays: ReturnType<typeof keepingLink>["replays"],
  topic: string | null,
  ...ids: readonly string[]
) {
  store.openTopic(topic);
  replays(topic, [listed("work", "home", "trip"), ...lineEvents(...ids)]);
  store.arrived(store.snapshot().id);
}

test("a channel left a moment ago comes back as it was drawn, with nothing to place again", () => {
  const { link, replays, openedTopics } = keepingLink(new Map());
  const store = keepingStore(link);
  visit(store, replays, null, "1", "2");
  const first = store.snapshot();
  visit(store, replays, "work", "3");
  expect(store.snapshot().kept.map((talk) => talk.id)).toEqual([first.id]);

  store.openTopic(null);
  const back = store.snapshot();
  expect(back.leaving).toBeNull();
  expect(back.id).toBe(first.id);
  expect(back.items).toBe(first.items);
  expect(openedTopics).toEqual(["work", null]);

  replays(null, [listed("work", "home", "trip"), ...lineEvents("1", "2")]);
  expect(store.snapshot().items).toBe(first.items);
  expect(store.snapshot().days).toBe(first.days);
  expect(store.snapshot().record).toBe(first.record);

  replays(null, [listed("work", "home", "trip"), ...lineEvents("1", "2", "4")]);
  const grown = store.snapshot();
  expect(grown.id).toBe(first.id);
  expect(grown.record).not.toBe(first.record);
  expect(grown.items.map((item) => item.id)).toEqual(["1", "2", "4"]);
  expect(grown.items[0]).toBe(first.items[0]);
});

test("nothing another PC said is kept once this one is joined", () => {
  const { link, replays, send } = keepingLink(new Map());
  const store = keepingStore(link);
  visit(store, replays, null, "1", "2");
  visit(store, replays, "work", "3");
  expect(store.snapshot().kept).toHaveLength(1);

  send({ kind: "forgot" });
  send({ kind: "recalling" });
  send({ kind: "topics", list: [], defaultUnread: false });
  send({ kind: "recalled" });
  store.arrived(store.snapshot().id);
  expect(store.snapshot().kept).toEqual([]);
  expect(store.snapshot().lines).toEqual([]);
});

test("words still coming for the channel just left do not join the one come back to", () => {
  const { link, send, replays } = keepingLink(new Map());
  const store = keepingStore(link);
  visit(store, replays, null, "1");
  visit(store, replays, "work", "2");
  store.openTopic(null);
  send({ kind: "line", line: line("3", "owner", "late") });
  expect(shown(store).items).toEqual(["1"]);
});

test("a card answered elsewhere while its channel was away shows its answer on return", () => {
  const { link, replays } = keepingLink(new Map());
  const store = keepingStore(link);
  const topics = listed("work");
  replays(null, [topics, { kind: "ask", ask: ask(1) }]);
  store.arrived(store.snapshot().id);
  visit(store, replays, "work", "2");
  store.openTopic(null);
  expect(store.snapshot().waitsOnOwner).toBe(true);
  replays(null, [
    topics,
    { kind: "ask", ask: ask(1) },
    { kind: "decided", id: 1, ok: true },
  ]);
  expect(store.snapshot().waitsOnOwner).toBe(false);
  const [item] = store.snapshot().items;
  expect(item?.kind === "card" && item.card).toMatchObject({
    answer: "allowed",
  });
});

test("only the last few channels stay drawn, and none that was scrolled up or taken away", () => {
  const { link, send, replays } = keepingLink(new Map());
  const store = keepingStore(link);
  const kept = () => store.snapshot().kept.map((talk) => talk.topic);
  visit(store, replays, null, "1");
  visit(store, replays, "work", "2");
  visit(store, replays, "home", "3");
  visit(store, replays, "trip", "4");
  expect(kept()).toEqual(["home", "work"]);

  store.stray(store.snapshot().id, true);
  visit(store, replays, "home", "3");
  expect(kept()).toEqual(["work"]);

  send(listed("home"));
  expect(kept()).toEqual([]);
});

test("a conversation of another PC is not kept behind the new one", () => {
  const { link, send, replays } = keepingLink(new Map());
  const store = keepingStore(link);
  visit(store, replays, null, "1");
  visit(store, replays, "work", "2");
  send({ kind: "recalling" });
  send(listed());
  send({ kind: "recalled" });
  store.arrived(store.snapshot().id);
  expect(store.snapshot().items).toEqual([]);
  expect(store.snapshot().kept).toEqual([]);
});
