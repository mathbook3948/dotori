import { expect, test } from "bun:test";
import type { Glance, Link, LinkEvent } from "../link/link";
import { glanceStore } from "./store";

function glancing() {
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
    glance() {
      said.push("glance");
      return true;
    },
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
    usage: () => false,
    watched: () => false,
    notices: () => false,
    openTopic: () => false,
    addTopic: () => false,
    removeTopic: () => false,
    close() {},
  };
  return { link, said, send: (event: LinkEvent) => receive?.(event) };
}

const GLANCE: Glance = {
  coming: [{ id: "brief", title: "Morning brief", under: "Tomorrow 8:00 AM" }],
  learned: [{ id: "f1", title: "Mina likes tea", under: "Today" }],
  changed: [{ id: "receipts", title: "receipts", under: null }],
};

test("nothing is asked of the PC until the drawer is looked at", () => {
  const { link, said, send } = glancing();
  const store = glanceStore(link);
  let changes = 0;
  store.subscribe(() => {
    changes += 1;
  });
  send({ kind: "again" });
  expect(said).toEqual([]);
  expect(store.snapshot()).toEqual({ coming: [], learned: [], changed: [] });

  store.look();
  expect(said).toEqual(["glance"]);
  send({ kind: "glance", glance: GLANCE });
  expect(store.snapshot()).toEqual(GLANCE);
  expect(changes).toBe(1);
});

test("a drawer that was looked at asks again once the PC is back", () => {
  const { link, said, send } = glancing();
  const store = glanceStore(link);
  store.subscribe(() => {});
  store.look();
  send({ kind: "glance", glance: GLANCE });
  send({ kind: "again" });
  expect(said).toEqual(["glance", "glance"]);
  expect(store.snapshot()).toEqual(GLANCE);
});

test("a drawer that starts open asks as soon as it is listened to", () => {
  const { link, said } = glancing();
  const store = glanceStore(link, true);
  expect(said).toEqual([]);
  store.subscribe(() => {});
  expect(said).toEqual(["glance"]);
});
