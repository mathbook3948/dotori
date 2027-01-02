import { expect, test } from "bun:test";
import type { LinkEvent } from "../link/link";
import { quietLink } from "../link/quiet";
import type { JoinFailure, Joined, Opened, Pairing, Pc } from "../link/pairing";
import { connectionStore, draftStore, scanGate, stepStore } from "./store";

const PC: Pc = { key: "k", name: "PC", addresses: ["a:1"] };
const SHORT = [5];

function testLink() {
  let receive: ((event: LinkEvent) => void) | null = null;
  let heard = false;
  const said: string[] = [];
  let closed = false;
  const { link } = quietLink({
    open(hear) {
      receive = hear;
      heard = true;
      return () => {
        receive = null;
      };
    },
    say(text) {
      said.push(text);
      return true;
    },
    decide(id, ok) {
      said.push(`${id}:${ok}`);
      return true;
    },
    retry() {
      said.push("retry");
      return true;
    },
    stopJob(id) {
      said.push(`stop:${id}`);
      return true;
    },
    readFile(path, at) {
      said.push(`read:${path}:${String(at)}`);
      return true;
    },
    answerForm(id) {
      said.push(`fill:${String(id)}`);
      return true;
    },
    watchScreen() {
      said.push("watch");
      return true;
    },
    nextFrame() {
      said.push("frame");
      return true;
    },
    toScreen(line) {
      said.push(`screen:${line}`);
      return true;
    },
    routines() {
      said.push("routines");
      return true;
    },
    turnRoutine(id, on) {
      said.push(`turn:${id}:${String(on)}`);
      return true;
    },
    removeRoutine(id) {
      said.push(`remove:${id}`);
      return true;
    },
    skills() {
      said.push("skills");
      return true;
    },
    skill(name) {
      said.push(`skill:${name}`);
      return true;
    },
    removeSkill(name, base) {
      said.push(`remove-skill:${name}:${base}`);
      return true;
    },
    changeSkill(name, base, body) {
      said.push(`change-skill:${name}:${base}:${body}`);
      return true;
    },
    memory(query) {
      said.push(`memory:${query}`);
      return true;
    },
    fact(id) {
      said.push(`fact:${id}`);
      return true;
    },
    forgetFact(id) {
      said.push(`forget:${id}`);
      return true;
    },
    splitAlias(id) {
      said.push(`split-alias:${id}`);
      return true;
    },
    splitGroupName(id) {
      said.push(`split-group-name:${id}`);
      return true;
    },
    leaveGroup(entity, group) {
      said.push(`leave-group:${entity}:${group}`);
      return true;
    },
    splitFact(id) {
      said.push(`split:${id}`);
      return true;
    },
    settings(part) {
      said.push(`settings:${part}`);
      return true;
    },
    setSetting(part, row, value) {
      said.push(`set:${part}:${row}:${value}`);
      return true;
    },
    usage(span) {
      said.push(`usage:${span}`);
      return true;
    },
    watched(watched) {
      said.push(`watched:${String(watched)}`);
      return true;
    },
    notices(stays, push) {
      said.push(`notices:${String(stays)}:${push?.pusher ?? "none"}`);
      return true;
    },
    openTopic(topic) {
      said.push(`open-topic:${topic ?? "default"}`);
      return true;
    },
    addTopic(name) {
      said.push(`add-topic:${name}`);
      return true;
    },
    removeTopic(id) {
      said.push(`remove-topic:${id}`);
      return true;
    },
    instructTopic(id, before, instructions) {
      said.push(`instruct-topic:${id ?? "default"}:${before}:${instructions}`);
      return true;
    },
    arrangeTopics(ids) {
      said.push(`arrange-topics:${ids.join()}`);
      return true;
    },
    close() {
      closed = true;
    },
  });
  return {
    link,
    said,
    closed: () => closed,
    live: () => heard && receive !== null && !closed,
    send: (event: LinkEvent) => receive?.(event),
  };
}

function testPairing(
  kept: Pc | null,
  joined: Joined = { kind: "joined", pc: PC },
  joinMs = 0,
) {
  const links: ReturnType<typeof testLink>[] = [];
  let keep: readonly Pc[] = kept === null ? [] : [kept];
  let refuse = 0;
  let stuck: JoinFailure | null = null;
  const pairing: Pairing = {
    kept: () => Promise.resolve(keep),
    seal: () => Promise.resolve("seal"),
    recall: () => null,
    forget: () => Promise.resolve(),
    keep(pcs) {
      keep = pcs;
      return Promise.resolve();
    },
    join: () => Bun.sleep(joinMs).then(() => joined),
    open(): Promise<Opened> {
      if (stuck !== null) {
        return Promise.resolve({ kind: "failed", why: stuck });
      }
      if (refuse > 0) {
        refuse -= 1;
        return Promise.resolve({ kind: "failed", why: "refused" });
      }
      const made = testLink();
      links.push(made);
      return Promise.resolve({
        kind: "opened",
        link: made.link,
        address: "a:1",
      });
    },
  };
  return {
    pairing,
    links,
    kept: () => keep,
    refuseNext: (times: number) => {
      refuse = times;
    },
    stickWith: (why: JoinFailure | null) => {
      stuck = why;
    },
  };
}

async function until(check: () => boolean) {
  for (let tries = 0; tries < 100 && !check(); tries += 1) {
    await Bun.sleep(2);
  }
  expect(check()).toBe(true);
}

const UNKEPT: readonly LinkEvent[] = [
  { kind: "forgot" },
  { kind: "recalling" },
  { kind: "topics", list: [], defaultUnread: false },
  { kind: "recalled" },
];

test("a page of the owner's opens the chat without a code, and never shows it failing", async () => {
  const welcoming = (joined: Joined) => {
    const made = testPairing(null, joined);
    const pairing: Pairing = {
      ...made.pairing,
      welcomed: () => Promise.resolve("link"),
    };
    const store = connectionStore(pairing, SHORT);
    const phases: string[] = [];
    store.subscribe(() => phases.push(store.snapshot().phase));
    return { ...made, store, phases };
  };
  const owner = welcoming({ kind: "joined", pc: PC });
  await until(() => owner.store.snapshot().phase === "open");
  expect(owner.phases).not.toContain("unpaired");
  expect(owner.kept()).toEqual([PC]);

  const refused = welcoming({ kind: "failed", why: "refused" });
  await until(() => refused.store.snapshot().phase === "unpaired");
  expect(refused.store.snapshot().failure).toBeNull();
  expect(refused.store.snapshot().joining).toBe(false);
});

test("a page of the owner's asks again when the PC is busy or the first try fails", async () => {
  const made = testPairing(null);
  let asked = 0;
  let joins = 0;
  const store = connectionStore(
    {
      ...made.pairing,
      welcomed() {
        asked += 1;
        return asked === 1
          ? Promise.reject(new Error("busy"))
          : Promise.resolve("link");
      },
      join() {
        joins += 1;
        return Promise.resolve<Joined>(
          joins === 1
            ? { kind: "failed", why: "refused" }
            : { kind: "joined", pc: PC },
        );
      },
    },
    [5, 5],
  );
  const phases: string[] = [];
  store.subscribe(() => phases.push(store.snapshot().phase));
  await until(() => store.snapshot().phase === "open");
  expect(asked).toBe(3);
  expect(phases).not.toContain("unpaired");
});

test("a phone with no PC kept waits to be paired", async () => {
  const store = connectionStore(testPairing(null).pairing, SHORT);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "unpaired");
});

test("a kept PC is opened, and the chat talks through it", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, SHORT);
  const heard: LinkEvent[] = [];
  store.link.open((event) => heard.push(event));
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  expect(store.link.say("hi", null, [], "m1")).toBe(true);
  expect(store.link.decide(7, true)).toBe(true);
  expect(fake.links[0]?.said).toEqual(["hi", "7:true"]);
  const line = {
    id: "1",
    speaker: "owner",
    origin: null,
    text: "hi",
    files: [],
    blocks: [],
    at: 1,
    quote: null,
  } as const;
  fake.links[0]?.send({ kind: "line", line });
  expect(heard).toEqual([...UNKEPT, { kind: "again" }, { kind: "line", line }]);
});

test("words are refused while no PC is open", () => {
  const store = connectionStore(testPairing(null).pairing, SHORT);
  expect(store.link.say("hi", null, [], "m1")).toBe(false);
  expect(store.link.decide(7, true)).toBe(false);
});

test("a dropped line is opened again, after a refusal too", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, SHORT);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  fake.refuseNext(1);
  fake.links[0]?.send({ kind: "closed" });
  expect(store.snapshot().phase).toBe("lost");
  expect(fake.links[0]?.closed()).toBe(true);
  await until(() => store.snapshot().phase === "open");
  expect(fake.links).toHaveLength(2);
});

test("a code that joins keeps the PC and opens it", async () => {
  const fake = testPairing(null);
  const store = connectionStore(fake.pairing, SHORT);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "unpaired");
  expect(await store.join("  code  ")).toBe(true);
  expect(fake.kept()).toEqual([PC]);
  expect(store.snapshot()).toEqual({
    phase: "open",
    pc: PC,
    joining: false,
    failure: null,
    blocked: null,
    pulling: false,
  });
});

test("joining another PC clears what the PC before it said", async () => {
  const fake = testPairing({ ...PC, key: "another" });
  const store = connectionStore(fake.pairing, SHORT);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  const heard: LinkEvent[] = [];
  store.link.open((event) => heard.push(event));
  expect(await store.join("code")).toBe(true);
  expect(heard).toEqual([{ kind: "closed" }, ...UNKEPT, { kind: "again" }]);
});

test("a code that fails says why and leaves the phone as it was", async () => {
  const store = connectionStore(
    testPairing(null, { kind: "failed", why: "unreadable" }).pairing,
    SHORT,
  );
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "unpaired");
  expect(await store.join("x")).toBe(false);
  expect(await store.join("   ")).toBe(false);
  expect(store.snapshot()).toEqual({
    phase: "unpaired",
    pc: null,
    joining: false,
    failure: "unreadable",
    blocked: null,
    pulling: false,
  });
});

test("the last listener leaving closes the line and stops trying", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, SHORT);
  const leave = store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  leave();
  await Bun.sleep(5);
  expect(fake.links[0]?.closed()).toBe(true);
  expect(store.link.say("hi", null, [], "m1")).toBe(false);
  await Bun.sleep(20);
  expect(fake.links).toHaveLength(1);
});

test("a listener that leaves and comes straight back, as when the screens are drawn anew, keeps the line", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, SHORT);
  const leave = store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  leave();
  const stay = store.subscribe(() => {});
  await Bun.sleep(20);
  expect(fake.links).toHaveLength(1);
  expect(fake.links[0]?.closed()).toBe(false);
  expect(store.snapshot().phase).toBe("open");
  stay();
});

test("joining while a retry waits leaves one live link", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, [20]);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  fake.links[0]?.send({ kind: "closed" });
  expect(store.snapshot().phase).toBe("lost");
  expect(await store.join("code")).toBe(true);
  await Bun.sleep(40);
  expect(fake.links.filter((made) => made.live())).toHaveLength(1);
});

test("a failed join while reconnecting leaves the link's own phase", async () => {
  const fake = testPairing(PC, { kind: "failed", why: "refused" }, 30);
  const store = connectionStore(fake.pairing, SHORT);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  fake.links[0]?.send({ kind: "closed" });
  const joining = store.join("code");
  await until(() => store.snapshot().phase === "open");
  expect(store.snapshot().joining).toBe(true);
  expect(await joining).toBe(false);
  expect(store.snapshot()).toEqual({
    phase: "open",
    pc: PC,
    joining: false,
    failure: "refused",
    blocked: null,
    pulling: false,
  });
});

test("staying away and back opens one link", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, SHORT);
  const leave = store.subscribe(() => {});
  leave();
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  await Bun.sleep(20);
  expect(fake.links.filter((made) => made.live())).toHaveLength(1);
});

test("a reopened link starts the chat over before its backlog", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, SHORT);
  const heard: LinkEvent[] = [];
  store.link.open((event) => heard.push(event));
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  fake.links[0]?.send({ kind: "closed" });
  await until(() => fake.links.length === 2);
  expect(heard).toEqual([
    ...UNKEPT,
    { kind: "again" },
    { kind: "closed" },
    { kind: "again" },
  ]);
});

test("a PC that cannot be opened by waiting stops the retries and asks for a code", async () => {
  const fake = testPairing(PC);
  fake.stickWith("other-version");
  const store = connectionStore(fake.pairing, SHORT);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "stuck");
  expect(store.snapshot().blocked).toBe("other-version");
  expect(store.snapshot().failure).toBeNull();
  await Bun.sleep(20);
  expect(store.snapshot().phase).toBe("stuck");
  fake.stickWith(null);
  expect(await store.join("code")).toBe(true);
  expect(store.snapshot()).toEqual({
    phase: "open",
    pc: PC,
    joining: false,
    failure: null,
    blocked: null,
    pulling: false,
  });
});

test("the code draft tells its listeners when it changes", () => {
  const draft = draftStore();
  let told = 0;
  const leave = draft.subscribe(() => {
    told += 1;
  });
  draft.write("dotori://a#b");
  expect(draft.snapshot()).toBe("dotori://a#b");
  leave();
  draft.write("");
  expect(told).toBe(1);
});

test("a scan screen takes one code however many times the camera reads it", () => {
  const gate = scanGate();
  expect(gate.take()).toBe(false);
  gate.open();
  expect(gate.take()).toBe(true);
  expect(gate.take()).toBe(false);
  gate.open();
  expect(gate.take()).toBe(true);
});

test("a first run greets, and a stuck phone opens on the step that joins", async () => {
  const fresh = connectionStore(testPairing(null).pairing, SHORT);
  const greeting = stepStore(fresh);
  greeting.subscribe(() => {});
  await until(() => fresh.snapshot().phase === "unpaired");
  expect(greeting.snapshot()).toBe("greeting");
  const fake = testPairing(PC);
  fake.stickWith("other-version");
  const stuck = connectionStore(fake.pairing, SHORT);
  const joining = stepStore(stuck);
  let told = 0;
  joining.subscribe(() => {
    told += 1;
  });
  await until(() => stuck.snapshot().phase === "stuck");
  expect(told).toBeGreaterThan(0);
  expect(joining.snapshot()).toBe("joining");
  joining.go("greeting");
  expect(joining.snapshot()).toBe("greeting");
  joining.forget();
  expect(joining.snapshot()).toBe("joining");
});

test("pulling while a retry waits opens the line at once", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, [60_000]);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  fake.links[0]?.send({ kind: "closed" });
  expect(store.snapshot().phase).toBe("lost");
  await store.refresh();
  expect(store.snapshot().phase).toBe("open");
  expect(fake.links.filter((made) => made.live())).toHaveLength(1);
});

test("the pull spins until a line settles, whichever round settles it", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, SHORT);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  const first = store.refresh();
  expect(store.snapshot().pulling).toBe(true);
  const second = store.refresh();
  await first;
  await second;
  expect(store.snapshot().phase).toBe("open");
  expect(store.snapshot().pulling).toBe(false);
  fake.stickWith("other-version");
  await store.refresh();
  expect(store.snapshot().phase).toBe("stuck");
  expect(store.snapshot().pulling).toBe(false);
});

test("pulling an open line opens a fresh one and starts the chat over", async () => {
  const fake = testPairing(PC);
  const store = connectionStore(fake.pairing, SHORT);
  const heard: LinkEvent[] = [];
  store.link.open((event) => heard.push(event));
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  await store.refresh();
  expect(fake.links[0]?.closed()).toBe(true);
  expect(fake.links.filter((made) => made.live())).toHaveLength(1);
  expect(heard).toEqual([
    ...UNKEPT,
    { kind: "again" },
    { kind: "closed" },
    { kind: "again" },
  ]);
});

test("pulling with no PC kept does nothing", async () => {
  const fake = testPairing(null);
  const store = connectionStore(fake.pairing, SHORT);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "unpaired");
  await store.refresh();
  expect(store.snapshot().phase).toBe("unpaired");
  expect(fake.links).toHaveLength(0);
});

test("what the phone kept is told before any PC answers", async () => {
  const fake = testPairing(PC);
  const kept: readonly LinkEvent[] = [
    { kind: "recalling" },
    { kind: "topic", topic: "work" },
    { kind: "recalled" },
  ];
  const store = connectionStore({ ...fake.pairing, recall: () => kept }, SHORT);
  const heard: LinkEvent[] = [];
  store.link.open((event) => heard.push(event));
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  expect(heard).toEqual([...kept, { kind: "again" }]);
  expect(store.link.recall("work")).toBe(true);
  expect(heard).toEqual([...kept, { kind: "again" }, ...kept]);
});

test("a phone the owner took away forgets what it kept, once, and one PC that lets it in saves it", async () => {
  const kept: readonly LinkEvent[] = [
    { kind: "recalling" },
    { kind: "recalled" },
  ];
  async function told(letIn: boolean) {
    const { pairing } = testPairing(PC);
    let forgot = 0;
    let asked = 0;
    const store = connectionStore(
      {
        ...pairing,
        kept: () => Promise.resolve([PC, LAPTOP]),
        recall: () => kept,
        forget() {
          forgot += 1;
          return Promise.resolve();
        },
        open(pc) {
          asked += 1;
          return letIn && pc.key === LAPTOP.key
            ? pairing.open(pc)
            : Promise.resolve({ kind: "removed" });
        },
      },
      SHORT,
    );
    const heard: LinkEvent[] = [];
    store.link.open((event) => heard.push(event));
    const leave = store.subscribe(() => {});
    await until(() => store.snapshot().phase === "open" || asked > 5);
    leave();
    return { forgot, heard };
  }
  expect(await told(false)).toEqual({ forgot: 1, heard: [...kept, ...UNKEPT] });
  expect(await told(true)).toEqual({
    forgot: 0,
    heard: [...kept, { kind: "again" }],
  });
});

const LAPTOP: Pc = { key: "l", name: "Laptop", addresses: ["l:1"] };
const TOWER: Pc = { key: "t", name: "Tower", addresses: ["t:1", "t:2"] };

function manyPcs(pcs: readonly Pc[]) {
  let kept = pcs;
  const asked: string[] = [];
  const links = new Map<string, ReturnType<typeof testLink>[]>();
  const answers = new Map<string, () => Promise<JoinFailure | null>>();
  const pairing: Pairing = {
    kept: () => Promise.resolve(kept),
    seal: () => Promise.resolve("seal"),
    recall: () => null,
    forget: () => Promise.resolve(),
    keep(next) {
      kept = next;
      return Promise.resolve();
    },
    join: () => Promise.resolve({ kind: "joined", pc: PC }),
    async open(pc): Promise<Opened> {
      asked.push(pc.key);
      const why = await answers.get(pc.key)?.();
      if (why !== undefined && why !== null) {
        return { kind: "failed", why };
      }
      const made = testLink();
      links.set(pc.key, [...(links.get(pc.key) ?? []), made]);
      return {
        kind: "opened",
        link: made.link,
        address: pc.addresses.at(-1) ?? "",
      };
    },
  };
  return {
    pairing,
    asked,
    kept: () => kept,
    link: (key: string) => links.get(key)?.at(-1),
    answer: (key: string, how: () => Promise<JoinFailure | null>) => {
      answers.set(key, how);
    },
  };
}

test("the PC used last is opened alone while it answers", async () => {
  const fake = manyPcs([PC, LAPTOP]);
  const store = connectionStore(fake.pairing, SHORT, 20);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  await Bun.sleep(30);
  expect(fake.asked).toEqual(["k"]);
  expect(store.snapshot().pc?.name).toBe("PC");
});

test("when the PC used last is off, another takes over and is used first from then on", async () => {
  const fake = manyPcs([PC, LAPTOP, TOWER]);
  fake.answer("k", () => Promise.resolve("refused"));
  fake.answer("l", () => Promise.resolve("refused"));
  const store = connectionStore(fake.pairing, SHORT, 60_000);
  const greeted: (string | undefined)[] = [];
  store.link.open((event) => {
    if (event.kind === "again") {
      greeted.push(store.snapshot().pc?.name);
    }
  });
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  expect(store.snapshot().pc?.name).toBe("Tower");
  expect(greeted).toEqual(["Tower"]);
  expect(fake.kept().map((pc) => pc.key)).toEqual(["t", "k", "l"]);
  expect(fake.kept()[0]?.addresses).toEqual(["t:2", "t:1"]);
});

test("a PC that takes too long lets the others try, and its late line is closed", async () => {
  const fake = manyPcs([PC, LAPTOP]);
  fake.answer("k", () => Bun.sleep(40).then(() => null));
  const store = connectionStore(fake.pairing, SHORT, 5);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  expect(store.snapshot().pc?.name).toBe("Laptop");
  await until(() => fake.link("k")?.closed() === true);
  expect(fake.link("l")?.live()).toBe(true);
});

test("the phone asks for a code only when no PC can be waited for", async () => {
  const fake = manyPcs([PC, LAPTOP]);
  fake.answer("k", () => Promise.resolve("other-version"));
  fake.answer("l", () => Promise.resolve("refused"));
  const store = connectionStore(fake.pairing, [60_000], 5);
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "lost");
  fake.answer("l", () => Promise.resolve("other-version"));
  await store.refresh();
  expect(store.snapshot().phase).toBe("stuck");
});

test("the PCs the open one names are kept, opened when it goes, and dropped when taken away", async () => {
  const fake = manyPcs([PC]);
  const store = connectionStore(fake.pairing, SHORT, 5);
  const heard: LinkEvent[] = [];
  store.link.open((event) => heard.push(event));
  store.subscribe(() => {});
  await until(() => store.snapshot().phase === "open");
  fake.link("k")?.send({
    kind: "pcs",
    pcs: [
      { key: "k", name: "PC", address: "a:1" },
      { key: "l", name: "Laptop", address: "l:1" },
      { key: "n", name: "Unreachable", address: null },
    ],
    gone: [],
  });
  expect(fake.kept()).toEqual([PC, LAPTOP]);
  expect(heard).toEqual([...UNKEPT, { kind: "again" }]);
  fake.answer("k", () => Promise.resolve("refused"));
  fake.link("k")?.send({ kind: "closed" });
  await until(() => store.snapshot().phase === "open");
  expect(store.snapshot().pc?.name).toBe("Laptop");
  fake.link("l")?.send({
    kind: "pcs",
    pcs: [{ key: "l", name: "Laptop", address: "l:9" }],
    gone: ["k"],
  });
  expect(fake.kept()).toEqual([{ ...LAPTOP, addresses: ["l:1", "l:9"] }]);
});
