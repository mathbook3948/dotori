import { expect, test } from "bun:test";
import type { FactRow, MemoryList } from "../link/link";
import { itemsOf, partHolding } from "./listed";

function fact(id: string): FactRow {
  return { id, text: `fact ${id}`, learned: "", subject: "" };
}

const LIST: MemoryList = {
  query: "",
  facts: [fact("a"), fact("b"), fact("c")],
  parts: [
    {
      id: "recent",
      name: "Recent",
      about: "",
      count: null,
      sections: [
        {
          id: "day-0",
          kind: "day",
          name: "Today",
          caption: "",
          names: [],
          groups: [],
          members: [],
          facts: [fact("a"), fact("b")],
        },
      ],
    },
    {
      id: "work",
      name: "Work",
      about: "",
      count: 1,
      sections: [
        {
          id: "rest",
          kind: "",
          name: "",
          caption: "",
          names: [],
          groups: [],
          members: [],
          facts: [fact("c")],
        },
      ],
    },
  ],
  empty: { id: "empty", title: "", hint: "" },
  failed: null,
};

function idsOf(list: MemoryList, part: string, after: string | null) {
  const aside = after === null ? null : { after, row: fact("old") };
  return itemsOf(list, part, aside).map(({ id }) => id);
}

test("a part lists its facts under their headings", () => {
  expect(idsOf(LIST, "recent", null)).toEqual(["head-day-0", "a", "b"]);
  expect(idsOf(LIST, "work", null)).toEqual(["head-rest", "c"]);
});

test("a search lists what it found, without headings", () => {
  expect(idsOf({ ...LIST, query: "fact" }, "work", null)).toEqual([
    "a",
    "b",
    "c",
  ]);
});

test("a fact no part lists any more shows under the one that led to it", () => {
  expect(idsOf(LIST, "recent", "a")).toEqual(["head-day-0", "a", "old", "b"]);
});

test("a fact no part lists never shows above the first heading", () => {
  expect(idsOf(LIST, "recent", "gone")).toEqual(["head-day-0", "a", "b"]);
});

test("a fact is looked for in the recent ones first, then in each part", () => {
  expect(partHolding(LIST, "b")).toBe("recent");
  expect(partHolding(LIST, "c")).toBe("work");
  expect(partHolding(LIST, "old")).toBeNull();
});
