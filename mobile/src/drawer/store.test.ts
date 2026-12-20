import { expect, test } from "bun:test";
import type { Link, LinkEvent } from "../link/link";
import { drawerStore } from "./store";

function glancing() {
  let asked = 0;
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
      asked += 1;
      return true;
    },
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
    usage: () => false,
    watched: () => false,
    notices: () => false,
    close() {},
  };
  return {
    link,
    asked: () => asked,
    send: (event: LinkEvent) => receive?.(event),
  };
}

const GLANCE = { routines: [], facts: [], skills: [{ id: "0", name: "s" }] };

test("opening the drawer asks the PC, and a reconnect asks again only while open", () => {
  const { link, asked, send } = glancing();
  const store = drawerStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "again" });
  expect(asked()).toBe(0);
  store.open();
  expect(store.snapshot().open).toBe(true);
  expect(asked()).toBe(1);
  send({ kind: "glanced", glance: GLANCE });
  expect(store.snapshot().glance).toEqual(GLANCE);
  send({ kind: "again" });
  expect(asked()).toBe(2);
  store.close();
  expect(store.snapshot()).toEqual({ open: false, glance: GLANCE });
  unsubscribe();
});
