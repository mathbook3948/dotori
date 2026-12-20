import { expect, test } from "bun:test";
import type { Link, LinkEvent, SettingsPage } from "../link/link";
import { settingsStore } from "./store";

function desk() {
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
    answerForm: () => false,
    watchScreen: () => false,
    nextFrame: () => false,
    toScreen: () => false,
    routines: () => false,
    turnRoutine: () => false,
    removeRoutine: () => false,
    skills: () => false,
    skill: () => false,
    removeSkill: () => false,
    confirmSkill: () => false,
    memory: () => false,
    fact: () => false,
    forgetFact: () => false,
    splitFact: () => false,
    settings(part) {
      said.push(`open:${part}`);
      return true;
    },
    setSetting(part, row, value, was) {
      said.push(`set:${part}:${row}:${value}:${was ?? "-"}`);
      return true;
    },
    usage: () => false,
    watched: () => false,
    notices: () => false,
    close() {},
  };
  return { link, said, send: (event: LinkEvent) => receive?.(event) };
}

function page(part: SettingsPage["part"], note: string | null): SettingsPage {
  return { part, title: part, rows: [], note };
}

test("the index is asked for once someone looks and kept apart from an opened part", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});

  send({ kind: "settings", page: page("index", null) });
  store.open("general");
  send({ kind: "settings", page: page("general", null) });

  expect(said).toEqual(["open:index", "open:general"]);
  expect(store.snapshot().index?.part).toBe("index");
  expect(store.snapshot().opened?.part).toBe("general");
  stop();
});

test("a change goes to the opened part and its answer, note and all, replaces the page", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  store.open("general");

  store.set("assistant", "밤톨");
  send({ kind: "settings", page: page("general", "too long") });

  expect(said.at(-1)).toBe("set:general:assistant:밤톨:-");
  expect(store.snapshot().opened?.note).toBe("too long");
  stop();
});

test("a page for a part no longer open is not shown, and a reconnect asks again", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  store.open("general");
  store.open("instructions");

  send({ kind: "settings", page: page("general", null) });
  send({ kind: "again" });

  expect(store.snapshot().opened).toBeNull();
  expect(said.slice(-2)).toEqual(["open:index", "open:instructions"]);
  stop();
});

test("a change shows at once, before the PC answers, and says what it changed from", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  store.open("general");
  send({
    kind: "settings",
    page: {
      part: "general",
      title: "general",
      rows: [
        {
          id: "assistant",
          label: "이름",
          under: null,
          value: { kind: "text", text: "도토리", longest: 20, lines: false },
        },
      ],
      note: "earlier",
    },
  });

  store.set("assistant", "밤톨");

  expect(store.snapshot().opened?.rows[0]?.value).toEqual({
    kind: "text",
    text: "밤톨",
    longest: 20,
    lines: false,
  });
  expect(store.snapshot().opened?.note).toBeNull();
  expect(said.at(-1)).toBe("set:general:assistant:밤톨:도토리");
  stop();
});
