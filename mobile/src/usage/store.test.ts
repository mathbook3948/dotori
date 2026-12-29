import { expect, test } from "bun:test";
import type { Link, LinkEvent, UsageReport } from "../link/link";
import { usageStore } from "./store";

function counting() {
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
    usage(span) {
      said.push(span);
      return true;
    },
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

function report(span: UsageReport["span"]): UsageReport {
  return {
    span,
    spans: [],
    empty: null,
    total: "",
    totals: [],
    bars: [],
    models: { title: "", rows: [] },
    works: { title: "", rows: [] },
  };
}

test("only the answer for the chosen span shows, and a new line asks again", () => {
  const { link, said, send } = counting();
  const store = usageStore(link);
  const unsubscribe = store.subscribe(() => {});
  store.choose("week");
  send({ kind: "usage", usage: report("today") });
  expect(store.snapshot().report).toBeNull();
  send({ kind: "usage", usage: report("week") });
  expect(store.snapshot().report?.span).toBe("week");
  store.choose("week");
  send({ kind: "again" });
  expect(said).toEqual(["today", "week", "week"]);
  unsubscribe();
});
