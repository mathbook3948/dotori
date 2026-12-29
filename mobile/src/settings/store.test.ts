import { expect, test } from "bun:test";
import type { Link, LinkEvent, SettingsPage } from "../link/link";
import { settingsStore } from "./store";

function desk() {
  const said: string[] = [];
  const line = { up: true };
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
    settings(part) {
      said.push(`open:${part}`);
      return true;
    },
    setSetting(part, row, value, was) {
      if (line.up) {
        said.push(`set:${part}:${row}:${value}:${was ?? "-"}`);
      }
      return line.up;
    },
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
  return { link, said, line, send: (event: LinkEvent) => receive?.(event) };
}

function page(part: SettingsPage["part"], note: string | null): SettingsPage {
  return { part, title: part, rows: [], empty: "", note, late: false };
}

test("each part is kept on its own, so opening one leaves the others as they were", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});

  store.open("general");
  send({ kind: "settings", page: page("general", null) });
  store.open("about");
  send({ kind: "settings", page: page("about", null) });

  expect(said).toEqual(["open:general", "open:about"]);
  expect(store.snapshot().pages.general?.part).toBe("general");
  expect(store.snapshot().pages.about?.part).toBe("about");
  stop();
});

test("a change goes to its part and its answer, note and all, replaces the page", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  store.open("general");

  store.set("general", "assistant", "밤톨");
  send({ kind: "settings", page: page("general", "too long") });

  expect(said.at(-1)).toBe("set:general:assistant:밤톨:-");
  expect(store.snapshot().pages.general?.note).toBe("too long");
  stop();
});

test("a reconnect asks again for every part looked at, and keeps what it showed meanwhile", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  store.open("general");
  store.open("instructions");
  send({ kind: "settings", page: page("general", null) });

  send({ kind: "again" });

  expect(said.slice(-2)).toEqual(["open:general", "open:instructions"]);
  expect(store.snapshot().pages.general?.part).toBe("general");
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
          group: "",
          value: {
            kind: "text",
            text: "도토리",
            longest: 20,
            lines: false,
            blank: "",
            digits: false,
          },
        },
      ],
      empty: "",
      note: "earlier",
      late: false,
    },
  });

  store.set("general", "assistant", "밤톨");

  expect(store.snapshot().pages.general?.rows[0]?.value).toEqual({
    kind: "text",
    text: "밤톨",
    longest: 20,
    lines: false,
    blank: "",
    digits: false,
  });
  expect(store.snapshot().pages.general?.note).toBeNull();
  expect(said.at(-1)).toBe("set:general:assistant:밤톨:도토리");
  stop();
});

test("looking at a part asks for it, and the part shows what came for it alone", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const general = store.of("general");

  const stop = general.subscribe(() => {});
  expect(said).toEqual(["open:general"]);
  expect(general.snapshot()).toBeNull();
  send({ kind: "settings", page: page("about", null) });
  expect(general.snapshot()).toBeNull();
  send({ kind: "settings", page: page("general", null) });

  expect(general.snapshot()?.part).toBe("general");
  expect(store.of("general")).toBe(general);
  stop();
});

test("a change made while the PC is out of reach goes out once it is back, and its answer is the page, so a refusal is not hidden by asking again", () => {
  const { link, said, line, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  store.open("general");
  send({
    kind: "settings",
    page: {
      ...page("general", null),
      rows: [
        {
          id: "name",
          label: "Name",
          under: null,
          group: "",
          value: {
            kind: "text",
            text: "Dot",
            longest: 40,
            lines: false,
            blank: "",
            digits: false,
          },
        },
      ],
    },
  });

  line.up = false;
  store.set("general", "name", "Acorn");
  line.up = true;
  send({ kind: "again" });
  send({ kind: "again" });

  expect(said).toEqual([
    "open:general",
    "set:general:name:Acorn:Dot",
    "open:general",
  ]);
  stop();
});

test("a page that comes late keeps the note shown, unless it brings its own", () => {
  const { link, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  send({ kind: "settings", page: page("model", "too long") });

  send({ kind: "settings", page: { ...page("model", null), late: true } });
  expect(store.snapshot().pages.model?.note).toBe("too long");
  send({ kind: "settings", page: { ...page("model", "off"), late: true } });
  expect(store.snapshot().pages.model?.note).toBe("off");
  send({ kind: "settings", page: page("model", null) });
  expect(store.snapshot().pages.model?.note).toBeNull();
  stop();
});

function named(text: string, note: string | null = null): SettingsPage {
  return {
    ...page("general", note),
    rows: [
      {
        id: "name",
        label: "Name",
        under: null,
        group: "",
        value: {
          kind: "text",
          text,
          longest: 40,
          lines: false,
          blank: "",
          digits: false,
        },
      },
    ],
  };
}

test("what was asked before a change does not bring the old value back, and the change's own answer is the page", () => {
  const { link, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  const shown = () => store.snapshot().pages.general;
  store.open("general");
  send({ kind: "settings", page: named("Dot") });

  store.open("general");
  store.set("general", "name", "Acorn");
  send({ kind: "settings", page: named("Dot") });
  expect(shown()).toEqual(named("Acorn"));
  send({ kind: "settings", page: { ...named("Dot"), late: true } });
  expect(shown()).toEqual(named("Acorn"));
  send({ kind: "settings", page: named("Dot", "too long") });
  expect(shown()).toEqual(named("Dot", "too long"));
  stop();
});

test("of two changes made at once, the first one's answer leaves the second shown and its refusal stays said", () => {
  const { link, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  const shown = () => store.snapshot().pages.general;
  store.open("general");
  send({ kind: "settings", page: named("Dot") });

  store.set("general", "name", "Acorn, the longest name");
  store.set("general", "name", "Acorn");
  send({ kind: "settings", page: named("Dot", "too long") });
  expect(shown()).toEqual(named("Acorn", "too long"));
  send({ kind: "settings", page: named("Acorn") });
  expect(shown()).toEqual(named("Acorn", "too long"));
  stop();
});

test("a change whose answer was lost with the link does not hold back the pages after it", () => {
  const { link, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  store.open("general");
  send({ kind: "settings", page: named("Dot") });

  store.set("general", "name", "Acorn");
  send({ kind: "again" });
  send({ kind: "settings", page: named("Dot") });
  expect(store.snapshot().pages.general).toEqual(named("Dot"));
  stop();
});

test("a change the PC failed to answer asks for the part again, and the next answer is the page", () => {
  const { link, said, send } = desk();
  const store = settingsStore(link);
  const stop = store.subscribe(() => {});
  store.open("general");
  send({ kind: "settings", page: named("Dot") });

  store.set("general", "name", "Acorn");
  send({
    kind: "unanswered",
    page: { page: "settings", part: "general" },
  });
  expect(said.slice(-2)).toEqual([
    "set:general:name:Acorn:Dot",
    "open:general",
  ]);
  send({ kind: "settings", page: named("Dot") });
  expect(store.snapshot().pages.general).toEqual(named("Dot"));

  const asked = said.length;
  store.open("general");
  send({
    kind: "unanswered",
    page: { page: "settings", part: "general" },
  });
  expect(said.length).toBe(asked + 1);
  stop();
});
