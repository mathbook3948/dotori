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
    answerForm: () => false,
    watchScreen: () => false,
    nextFrame: () => false,
    toScreen: () => false,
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
    confirmSkill(name, base) {
      said.push(`confirm:${name}:${base}`);
      return true;
    },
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
  confirmed: false,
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

test("confirming names the skill as it was seen and asks for it again", () => {
  const { link, said, send } = shelving();
  const store = skillsStore(link);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "skills", list: LIST });
  store.open("b");
  send({ kind: "skill", name: "b", skill: PAGE });
  store.confirm(PAGE);
  expect(said.slice(-2)).toEqual(["confirm:b:seen", "skill:b"]);
  send({ kind: "skill", name: "b", skill: { ...PAGE, confirmed: true } });
  expect(store.snapshot().opened?.page?.confirmed).toBe(true);
  unsubscribe();
});
