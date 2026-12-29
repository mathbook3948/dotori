import { expect, test } from "bun:test";
import type { Link, LinkEvent, Persona } from "../link/link";
import { speak, words, wordsFor } from "../words";
import { heldShelf } from "./shelving";
import { speechStore } from "./store";

function heard() {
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
  return { link, send: (event: LinkEvent) => receive?.(event) };
}

function persona(language: string): Persona {
  return {
    name: "도토리",
    language,
    kind: "acorn",
    texture: "plain",
    body: "acorn",
    top: "bark",
  };
}

test("the phone speaks the language the PC's settings keep and keeps it for the next start", () => {
  const { link, send } = heard();
  const shelf = heldShelf();
  const store = speechStore(link, shelf, "en");
  let told = 0;
  const stop = store.subscribe(() => {
    told += 1;
  });

  send({ kind: "persona", persona: persona("ko") });

  expect(store.snapshot()).toEqual({ id: "ko" });
  expect(words.settings).toBe(wordsFor("ko").settings);
  expect(shelf.read()).toBe("ko");
  expect(told).toBe(1);
  stop();
  speak("ko");
});

test("a PC that names no language, or the one already spoken, changes nothing", () => {
  const { link, send } = heard();
  const shelf = heldShelf();
  const store = speechStore(link, shelf, "ko");
  let told = 0;
  const stop = store.subscribe(() => {
    told += 1;
  });

  send({ kind: "persona", persona: persona("") });
  send({ kind: "persona", persona: persona("ko") });

  expect(told).toBe(0);
  expect(shelf.read()).toBeNull();
  stop();
});
