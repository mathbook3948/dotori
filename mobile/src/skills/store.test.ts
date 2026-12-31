import { expect, test } from "bun:test";
import type { SkillList, SkillPage } from "../link/link";
import type { Back } from "../back/store";
import { quietLink } from "../link/quiet";
import { skillsStore } from "./store";

function shelving() {
  const said: string[] = [];
  const { link, send } = quietLink({
    skills() {
      said.push("skills");
      return true;
    },
    skill(name) {
      said.push(`skill:${name}`);
      return true;
    },
    changeSkill(name, base, body) {
      said.push(`change:${name}:${base}:${body}`);
      return true;
    },
    removeSkill(name, base) {
      said.push(`remove:${name}:${base}`);
      return true;
    },
  });
  return { link, said, send };
}

const LIST: SkillList = {
  about: "",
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

const STILL: Back = { addEventListener: () => ({ remove: () => {} }) };

const ANSWER = { kind: "skill", changed: false, refused: null } as const;

test("the list comes once shown, and an opened skill takes only its own answer", () => {
  const { link, said, send } = shelving();
  const store = skillsStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "skills", list: LIST });
  store.open("b");
  expect(store.snapshot().opened).toEqual({
    name: "b",
    page: null,
    gone: false,
    edit: null,
  });
  send({ ...ANSWER, name: "a", skill: { ...PAGE, name: "a" } });
  expect(store.snapshot().opened?.page).toBeNull();
  send({ ...ANSWER, name: "b", skill: PAGE });
  expect(store.snapshot().opened?.page).toEqual(PAGE);
  send({ kind: "again" });
  expect(said).toEqual(["skills", "skill:b", "skills", "skill:b"]);
  send({ ...ANSWER, name: "b", skill: null });
  expect(store.snapshot().opened?.gone).toBe(true);
  unsubscribe();
});

test("each site's icon is the newest the PC said, and outlasts a removal", () => {
  const { link, send } = shelving();
  const store = skillsStore(link, STILL);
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
  const store = skillsStore(link, STILL);
  store.open("b");
  expect(said).toEqual([]);
  const unsubscribe = store.subscribe(() => {});
  expect(said).toEqual(["skills", "skill:b"]);
  send({ ...ANSWER, name: "b", skill: PAGE });
  expect(store.snapshot().opened?.page).toEqual(PAGE);
  unsubscribe();
  store.subscribe(() => {});
  expect(said).toEqual(["skills", "skill:b", "skills"]);
});

test("removing names the skill as it was seen and leaves the list at once", () => {
  const { link, said, send } = shelving();
  const store = skillsStore(link, STILL);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "skills", list: LIST });
  store.open("b");
  store.remove(PAGE);
  expect(said.at(-1)).toBe("remove:b:seen");
  expect(store.snapshot().opened).toBeNull();
  expect(store.snapshot().list?.skills.map((row) => row.id)).toEqual(["a"]);
  unsubscribe();
});

function editing() {
  const { link, said, send } = shelving();
  const store = skillsStore(link, STILL);
  store.subscribe(() => {});
  store.open("b");
  send({ ...ANSWER, name: "b", skill: PAGE });
  store.edit();
  return { store, said, send, edit: () => store.snapshot().opened?.edit };
}

test("a saved text closes the edit, and one typed on meanwhile stays open", () => {
  const { store, said, send, edit } = editing();
  store.write("one");
  store.save();
  store.save();
  expect(said.filter((line) => line.startsWith("change"))).toEqual([
    "change:b:seen:one",
  ]);
  store.write("two");
  const saved = { ...PAGE, text: "one", base: "next" };
  send({ ...ANSWER, name: "b", skill: saved, changed: true });
  expect(edit()).toMatchObject({ text: "two", base: "next", saving: null });
  store.save();
  expect(said.at(-1)).toBe("change:b:next:two");
  send({
    ...ANSWER,
    name: "b",
    skill: { ...saved, text: "two" },
    changed: true,
  });
  expect(edit()).toBeNull();
});

test("a refused text stays with the reason, and still names what the owner saw", () => {
  const { store, said, send, edit } = editing();
  store.write("one");
  store.save();
  const other = { ...PAGE, text: "theirs", base: "other" };
  send({ ...ANSWER, name: "b", skill: other, refused: "changed elsewhere" });
  expect(edit()).toMatchObject({ text: "one", refused: "changed elsewhere" });
  store.save();
  expect(said.at(-1)).toBe("change:b:seen:one");
});

test("leaving asks first only when something was written", () => {
  const { store, edit } = editing();
  expect(store.leave("list")).toBe(true);
  expect(edit()).toBeNull();
  store.edit();
  store.write("one");
  expect(store.leave("list")).toBe(false);
  expect(edit()?.leaving).toBe("list");
  store.stay();
  expect(edit()).toMatchObject({ text: "one", leaving: null });
  store.discard();
  expect(edit()).toBeNull();
});

test("a line that dropped while saving lets the owner save again", () => {
  const { store, said, send } = editing();
  store.write("one");
  store.save();
  send({ kind: "again" });
  store.save();
  expect(said.filter((line) => line.startsWith("change"))).toHaveLength(2);
});

test("a text the PC kept before the line dropped closes the edit once it is seen", () => {
  const { store, send, edit } = editing();
  store.write("one");
  store.save();
  send({ kind: "again" });
  send({ ...ANSWER, name: "b", skill: { ...PAGE, text: "one", base: "next" } });
  expect(edit()).toBeNull();
});
