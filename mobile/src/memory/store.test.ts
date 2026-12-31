import { expect, test } from "bun:test";
import type {
  FactPage,
  FactRow,
  MemoryList,
  MemorySection,
} from "../link/link";
import { quietLink } from "../link/quiet";
import { memoryStore, nothingKept, partOf } from "./store";

function remembering() {
  const said: string[] = [];
  const { link, send } = quietLink({
    memory(query) {
      said.push(`memory:${query}`);
      return true;
    },
    fact(id) {
      said.push(`fact:${id}`);
      return true;
    },
    forgetFact(id) {
      said.push(`forget:${id}`);
      return true;
    },
    splitAlias(id) {
      said.push(`split-alias:${id}`);
      return true;
    },
    splitGroupName(id) {
      said.push(`split-group-name:${id}`);
      return true;
    },
    leaveGroup(entity, group) {
      said.push(`leave-group:${entity}:${group}`);
      return true;
    },
    splitFact(id) {
      said.push(`split:${id}`);
      return true;
    },
    settings(part) {
      said.push(`settings:${part}`);
      return true;
    },
    setSetting(part, row, value) {
      said.push(`set:${part}:${row}:${value}`);
      return true;
    },
  });
  return { link, said, send };
}

function rowOf(id: string): FactRow {
  return { id, text: `fact ${id}`, learned: "Today", subject: "" };
}

function sectionOf(id: string, facts: readonly string[]): MemorySection {
  return {
    id,
    kind: "rest",
    name: "",
    caption: "",
    names: [],
    groups: [],
    members: [],
    facts: facts.map(rowOf),
  };
}

function listOf(query: string, ids: readonly string[]): MemoryList {
  return {
    query,
    facts: ids.map(rowOf),
    parts:
      query === "" && ids.length > 0
        ? [
            {
              id: "recent",
              name: "Recent",
              about: "",
              count: null,
              sections: [sectionOf("day-0", ids)],
            },
            ...ids.map((id) => ({
              id: `part-${id}`,
              name: id,
              about: "",
              count: 1,
              sections: [sectionOf("rest", [id])],
            })),
          ]
        : [],
    empty: { id: "empty", title: "none", hint: "" },
    failed: null,
  };
}

const PAGE: FactPage = {
  id: "b",
  text: "fact b",
  learned: "2026-12-19",
  heard: [],
  around: [],
};

test("only the answer to the newest search shows", () => {
  const { link, said, send } = remembering();
  const store = memoryStore(link, null);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "memory", list: listOf("", ["a", "b"]) });
  store.search("t");
  store.search("te ");
  send({ kind: "memory", list: listOf("t", ["a"]) });
  expect(store.snapshot().list?.query).toBe("");
  send({ kind: "memory", list: listOf("te", []) });
  expect(store.snapshot().query).toBe("te ");
  expect(store.snapshot().list?.facts).toEqual([]);
  expect(said).toEqual(["memory:", "memory:t", "memory:te"]);
  unsubscribe();
});

test("an opened fact takes only its own answer and is asked again on a new line", () => {
  const { link, said, send } = remembering();
  const store = memoryStore(link, null);
  const unsubscribe = store.subscribe(() => {});
  store.open("b");
  send({ kind: "fact", id: "a", fact: { ...PAGE, id: "a" } });
  expect(store.snapshot().facts["a"]).toBeUndefined();
  expect(store.snapshot().facts["b"]).toEqual({ page: null, gone: false });
  send({ kind: "fact", id: "b", fact: PAGE });
  expect(store.snapshot().facts["b"]?.page).toEqual(PAGE);
  send({ kind: "again" });
  expect(said).toEqual(["memory:", "fact:b", "memory:", "fact:b"]);
  send({ kind: "fact", id: "b", fact: null });
  expect(store.snapshot().facts["b"]?.gone).toBe(true);
  unsubscribe();
});

test("a fact opened before its screen listens is asked for once the screen does", () => {
  const { link, said, send } = remembering();
  const store = memoryStore(link, null);
  store.open("b");
  expect(said).toEqual([]);
  const unsubscribe = store.subscribe(() => {});
  expect(said).toEqual(["memory:", "fact:b"]);
  send({ kind: "fact", id: "b", fact: PAGE });
  expect(store.snapshot().facts["b"]?.page).toEqual(PAGE);
  unsubscribe();
  store.subscribe(() => {});
  expect(said).toEqual(["memory:", "fact:b", "memory:"]);
});

test("a previously viewed fact opened again before its screen listens is asked for anew", () => {
  const { link, said, send } = remembering();
  const store = memoryStore(link, null);
  store.open("b");
  const first = store.subscribe(() => {});
  send({ kind: "fact", id: "b", fact: PAGE });
  first();

  store.open("b");
  expect(said).toEqual(["memory:", "fact:b"]);
  expect(store.snapshot().facts["b"]?.page).toEqual(PAGE);
  const second = store.subscribe(() => {});
  expect(said).toEqual(["memory:", "fact:b", "memory:", "fact:b"]);
  const edited: FactPage = { ...PAGE, text: "fact b edited" };
  send({ kind: "fact", id: "b", fact: edited });
  expect(store.snapshot().facts["b"]).toEqual({ page: edited, gone: false });
  second();

  store.open("b");
  const third = store.subscribe(() => {});
  expect(said).toEqual([
    "memory:",
    "fact:b",
    "memory:",
    "fact:b",
    "memory:",
    "fact:b",
  ]);
  send({ kind: "fact", id: "b", fact: null });
  expect(store.snapshot().facts["b"]).toEqual({ page: null, gone: true });
  third();
});

test("forgetting leaves the list at once and marks the fact gone", () => {
  const { link, said, send } = remembering();
  const store = memoryStore(link, null);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "memory", list: listOf("", ["a", "b"]) });
  store.open("b");
  send({ kind: "fact", id: "b", fact: PAGE });
  store.forget("b");
  expect(said.at(-1)).toBe("forget:b");
  expect(store.snapshot().list?.facts.map((row) => row.id)).toEqual(["a"]);
  expect(store.snapshot().facts["b"]).toEqual({ page: null, gone: true });
  unsubscribe();
});

test("taking back what tidying merged tells the PC and drops the row at once", () => {
  const { link, said, send } = remembering();
  const store = memoryStore(link, null);
  const unsubscribe = store.subscribe(() => {});
  store.open("kept");
  send({
    kind: "fact",
    id: "kept",
    fact: {
      id: "kept",
      text: "lives in Busan",
      learned: "2026-12-19",
      heard: [],
      around: [
        {
          id: "0:taken",
          label: "Merged",
          text: "Busan is home",
          when: "2026-12-18",
          opens: null,
          undo: { fact: "taken", label: "Split" },
        },
        {
          id: "1:old",
          label: "Replaced",
          text: "lives in Seoul",
          when: "2026",
          opens: "old",
          undo: null,
        },
      ],
    },
  });
  store.split("kept", "taken");
  expect(said.at(-1)).toBe("split:taken");
  expect(
    store.snapshot().facts["kept"]?.page?.around.map((row) => row.id),
  ).toEqual(["1:old"]);
  unsubscribe();
});

test("a search that found nothing is not a memory with nothing kept", () => {
  expect(nothingKept(listOf("", []))).toBe(true);
  expect(nothingKept(listOf("acorn", []))).toBe(false);
  expect(nothingKept(listOf("", ["a"]))).toBe(false);
});

test("a fact the store starts with is asked for with the first list", () => {
  const { link, said, send } = remembering();
  const store = memoryStore(link, "a");
  const unsubscribe = store.subscribe(() => {});
  expect(said).toEqual(["memory:", "fact:a"]);
  send({ kind: "fact", id: "a", fact: { ...PAGE, id: "a" } });
  expect(store.snapshot().facts["a"]?.page?.id).toBe("a");
  unsubscribe();
});

test("an erased fact leaves its part, and a part it leaves empty goes too", () => {
  const { link, send } = remembering();
  const store = memoryStore(link, null);
  const unsubscribe = store.subscribe(() => {});
  send({ kind: "memory", list: listOf("", ["a", "b"]) });
  store.forget("a");
  const list = store.snapshot().list;
  expect(list?.parts.map((part) => part.id)).toEqual(["recent", "part-b"]);
  expect(
    list === null
      ? []
      : partOf(list, "recent")?.sections[0]?.facts.map((row) => row.id),
  ).toEqual(["b"]);
  expect(list === null ? null : partOf(list, "part-a")).toBe(null);
  unsubscribe();
});

test("a name split off and a member taken out leave their headings at once", () => {
  const { link, said, send } = remembering();
  const store = memoryStore(link, null);
  store.subscribe(() => {});
  const name = { id: "a1", name: "Minnie" };
  const old = { id: "g1", name: "Us" };
  const person: MemorySection = {
    ...sectionOf("e1", ["a"]),
    kind: "person",
    names: [name],
    groups: [{ id: "Family", name: "Family", names: [old] }],
  };
  const family: MemorySection = {
    ...sectionOf("e2", ["b"]),
    kind: "group",
    name: "Family",
    names: [old],
    members: [{ id: "e1", name: "Mina" }],
  };
  const part = { id: "people", name: "People", about: "", count: 2 };
  send({
    kind: "memory",
    list: {
      ...listOf("", ["a", "b"]),
      parts: [{ ...part, sections: [person, family] }],
    },
  });
  const sections = () => store.snapshot().list?.parts[0]?.sections;
  store.splitAlias("a1");
  expect(sections()?.map(({ names }) => names)).toEqual([[], [old]]);
  store.splitGroupName("g1");
  expect(sections()?.map(({ names }) => names)).toEqual([[], []]);
  expect(sections()?.[0]?.groups).toEqual([
    { id: "Family", name: "Family", names: [] },
  ]);
  store.leaveGroup("e1", "Family");
  expect(sections()?.[0]?.groups).toEqual([]);
  expect(sections()?.[1]?.members).toEqual([]);
  expect(said.slice(-3)).toEqual([
    "split-alias:a1",
    "split-group-name:g1",
    "leave-group:e1:Family",
  ]);
});

test("a list asked for before a change arrives with the change in it", () => {
  const { link, send } = remembering();
  const store = memoryStore(link, null);
  store.subscribe(() => {});
  store.search("fact");
  store.forget("a");
  const ids = () => store.snapshot().list?.facts.map(({ id }) => id);
  send({ kind: "memory", list: listOf("", ["a", "b"]) });
  send({ kind: "memory", list: listOf("fact", ["a", "b"]) });
  expect(ids()).toEqual(["b"]);
  store.search("fact");
  send({ kind: "memory", list: listOf("fact", ["a", "b"]) });
  expect(ids()).toEqual(["a", "b"]);
});
