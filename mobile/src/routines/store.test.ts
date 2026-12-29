import { expect, test } from "bun:test";
import type { Link, LinkEvent, RoutineList } from "../link/link";
import { routinesStore } from "./store";

function listing() {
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
    watchScreen: () => false,
    nextFrame: () => false,
    toScreen: () => false,
    glance: () => false,
    find: () => false,
    past: () => false,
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
  return { link, said, send: (event: LinkEvent) => receive?.(event) };
}

const LIST: RoutineList = {
  routines: [
    {
      id: "a",
      name: "A",
      about: "",
      under: "every day",
      next: "tomorrow",
      on: true,
      failed: null,
      app: null,
    },
    {
      id: "b",
      name: "B",
      about: "",
      under: "sundays",
      next: null,
      on: false,
      failed: null,
      app: "slack",
    },
  ],
  broken: [],
  empty: { id: "empty", title: "none", hint: "ask" },
  failed: "could not",
};

test("the page asks the PC once it is shown, and again after a reconnect", () => {
  const { link, said, send } = listing();
  const store = routinesStore(link);
  const unsubscribe = store.subscribe(() => {});
  store.subscribe(() => {});
  expect(said).toEqual(["routines"]);
  expect(store.snapshot()).toBeNull();
  send({ kind: "routines", list: LIST });
  expect(store.snapshot()).toEqual(LIST);
  send({ kind: "again" });
  expect(said).toEqual(["routines", "routines"]);
  unsubscribe();
});

test("turning and removing show at once, and the PC's page settles them", () => {
  const { link, said, send } = listing();
  const store = routinesStore(link);
  const unsubscribe = store.subscribe(() => {});
  store.turn("a", false);
  expect(said).toEqual(["routines"]);
  send({ kind: "routines", list: LIST });
  store.turn("a", false);
  expect(store.snapshot()?.routines[0]?.on).toBe(false);
  expect(store.snapshot()?.failed).toBeNull();
  store.remove("b");
  expect(store.snapshot()?.routines.map((row) => row.id)).toEqual(["a"]);
  expect(said).toEqual(["routines", "turn:a:false", "remove:b"]);
  send({ kind: "routines", list: LIST });
  expect(store.snapshot()).toEqual(LIST);
  unsubscribe();
});
