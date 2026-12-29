import { expect, test } from "bun:test";
import type { Link, LinkEvent, SkillList, SkillPage } from "../link/link";
import { skillsStore } from "./store";

function shelving() {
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
    skills() {
      said.push("skills");
      return true;
    },
    skill(name) {
      said.push(`skill:${name}`);
      return true;
    },
    removeSkill(name, base) {
      said.push(`remove:${name}:${base}`);
      return true;
    },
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

const LIST: SkillList = {
  skills: [
    { id: "a", name: "a", summary: "A", files: 1, site: null },
    { id: "b", name: "b", summary: "B", files: 2, site: "b.example.com" },
  ],
  broken: [],
  empty: { id: "empty", title: "none", hint: "ask" },
  failed: null,
};

const PAGE: SkillPage = {
  name: "b",
  description: "B",
  site: "b.example.com",
  body: [],
  text: "",
  base: "seen",
  files: [],
};

test("the list comes once shown, and an opened skill takes only its own answer", () => {
  const { link, said, send } = shelving();
  const store = skillsStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "skills", list: LIST });
  store.open("b");
  expect(store.snapshot().opened).toEqual({
    name: "b",
    page: null,
    gone: false,
  });
  send({ kind: "skill", name: "a", skill: { ...PAGE, name: "a" } });
  expect(store.snapshot().opened?.page).toBeNull();
  send({ kind: "skill", name: "b", skill: PAGE });
  expect(store.snapshot().opened?.page).toEqual(PAGE);
  send({ kind: "again" });
  expect(said).toEqual(["skills", "skill:b", "skills", "skill:b"]);
  send({ kind: "skill", name: "b", skill: null });
  expect(store.snapshot().opened?.gone).toBe(true);
  unsubscribe();
});

test("each site's icon is the newest the PC said, and outlasts a removal", () => {
  const { link, send } = shelving();
  const store = skillsStore(link);
  const unsubscribe = store.subscribe(() => {});
  expect(store.snapshot().icons.size).toBe(0);
  const reading = { site: "b.example.com", picture: null, reading: true };
  send({ kind: "siteIcons", icons: [reading] });
  send({ kind: "skills", list: LIST });
  expect(store.snapshot().icons.get("b.example.com")).toEqual(reading);
  const read = { site: "b.example.com", picture: "aWNvbg==", reading: false };
  send({ kind: "siteIcons", icons: [read] });
  expect(store.snapshot().icons.get("b.example.com")).toEqual(read);
  store.remove({ ...PAGE, name: "a" });
  expect(store.snapshot().icons.get("b.example.com")).toEqual(read);
  unsubscribe();
});

test("a skill opened before its screen listens is asked for once the screen does", () => {
  const { link, said, send } = shelving();
  const store = skillsStore(link);
  store.open("b");
  expect(said).toEqual([]);
  const unsubscribe = store.subscribe(() => {});
  expect(said).toEqual(["skills", "skill:b"]);
  send({ kind: "skill", name: "b", skill: PAGE });
  expect(store.snapshot().opened?.page).toEqual(PAGE);
  unsubscribe();
  store.subscribe(() => {});
  expect(said).toEqual(["skills", "skill:b", "skills"]);
});

test("removing names the skill as it was seen and leaves the list at once", () => {
  const { link, said, send } = shelving();
  const store = skillsStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "skills", list: LIST });
  store.open("b");
  store.remove(PAGE);
  expect(said.at(-1)).toBe("remove:b:seen");
  expect(store.snapshot().opened).toBeNull();
  expect(store.snapshot().list?.skills.map((row) => row.id)).toEqual(["a"]);
  unsubscribe();
});
