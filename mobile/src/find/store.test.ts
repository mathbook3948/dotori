import { expect, test } from "bun:test";
import type { Finds, Hit, PastLine } from "../link/link";
import { quietLink } from "../link/quiet";
import { arrival } from "../page/arrival";
import {
  arrivedFind,
  arrivedPast,
  findStore,
  soughtLine,
  stretchOf,
} from "./store";

function finding() {
  const said: string[] = [];
  const { link, send } = quietLink({
    find(query, before) {
      said.push(`find:${query}:${before ?? ""}`);
      return true;
    },
    past(id, toward) {
      said.push(`past:${id}:${toward}`);
      return true;
    },
  });
  return { link, said, send };
}

function hit(record: string): Hit {
  return {
    id: `${record}:0`,
    record,
    nth: 0,
    who: "Me",
    text: `said ${record}`,
    marks: [],
    day: null,
  };
}

function found(records: readonly string[], next: string | null): Finds {
  return { hits: records.map(hit), next, none: "none", failed: null };
}

function said(record: string): PastLine {
  return {
    id: record,
    nth: 0,
    line: {
      id: `${record}:0`,
      speaker: "owner",
      origin: null,
      text: record,
      files: [],
      blocks: [],
      at: 1,
      quote: null,
    },
  };
}

test("only the answer to what is typed now shows, and more is added after it", () => {
  const { link, said: asked, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  store.search("t");
  store.search("tea ");
  send({ kind: "found", query: "t", before: null, found: found(["a"], null) });
  expect(store.snapshot().looked.hits).toEqual([]);
  expect(store.snapshot().looked.answered).toBe(false);
  send({
    kind: "found",
    query: "tea",
    before: null,
    found: found(["c", "b"], "b"),
  });
  expect(store.snapshot().looked.answered).toBe(true);
  store.more();
  store.more();
  send({ kind: "found", query: "tea", before: "b", found: found(["a"], null) });
  expect(store.snapshot().looked.hits.map((one) => one.record)).toEqual([
    "c",
    "b",
    "a",
  ]);
  expect(store.snapshot().looked.next).toBeNull();
  expect(asked).toEqual(["find:t:", "find:tea:", "find:tea:b"]);
});

test("a found line that arrived tells so once, and leaving it keeps the search", () => {
  const { link, said: asked, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  store.search("tea");
  let arrived = 0;
  store.open(hit("m"), () => {
    arrived += 1;
  });
  expect(stretchOf(store.snapshot())).toBeNull();
  const run = { lines: [said("m")], older: null, newer: null, failed: null };
  send({ kind: "past", id: "m", toward: "around", run });
  send({ kind: "past", id: "m", toward: "around", run });
  expect(arrived).toBe(1);
  expect(stretchOf(store.snapshot())?.query).toBe("tea");
  store.leave();
  expect(stretchOf(store.snapshot())).toBeNull();
  expect(store.snapshot().looked.query).toBe("tea");
  store.again();
  expect(asked).toEqual(["find:tea:", "past:m:around", "find:tea:"]);
});

test("a found line that could not be read is no place to turn to", () => {
  const { link, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  let arrived = false;
  store.open(hit("m"), () => {
    arrived = true;
  });
  send({
    kind: "past",
    id: "m",
    toward: "around",
    run: { lines: [], older: null, newer: null, failed: "gone" },
  });
  expect(arrived).toBe(false);
  expect(stretchOf(store.snapshot())).toBeNull();
  expect(store.snapshot().opened?.failed).toBe("gone");
});

test("clearing the field shows nothing and ends the search on the PC", () => {
  const { link, said: asked, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  store.search("tea");
  send({
    kind: "found",
    query: "tea",
    before: null,
    found: found(["a"], null),
  });
  store.search("");
  expect(store.snapshot().looked.hits).toEqual([]);
  expect(store.snapshot().looked.answered).toBe(true);
  expect(asked).toEqual(["find:tea:", "find::"]);
});

test("a found line opens the conversation around it, which grows on both sides", () => {
  const { link, said: asked, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  store.open(hit("m"));
  const opened = store.snapshot().opened;
  expect(opened === null ? null : soughtLine(opened)).toBe("m:0");
  send({
    kind: "past",
    id: "m",
    toward: "around",
    run: {
      lines: [said("l"), said("m"), said("n")],
      older: "l",
      newer: "n",
      failed: null,
    },
  });
  store.older();
  store.older();
  send({
    kind: "past",
    id: "l",
    toward: "before",
    run: { lines: [said("k")], older: null, newer: null, failed: null },
  });
  store.newer();
  send({
    kind: "past",
    id: "n",
    toward: "after",
    run: { lines: [said("o")], older: null, newer: "o", failed: null },
  });
  send({
    kind: "past",
    id: "n",
    toward: "after",
    run: { lines: [said("o")], older: null, newer: "o", failed: null },
  });
  const now = store.snapshot().opened;
  expect(now?.lines.map((one) => one.id)).toEqual(["k", "l", "m", "n", "o"]);
  expect([now?.older, now?.newer]).toEqual([null, "o"]);
  expect(asked).toEqual(["past:m:around", "past:l:before", "past:n:after"]);
});

test("what was asked before anything listened, or before the PC came back, is asked again", () => {
  const { link, said: asked, send } = finding();
  const store = findStore(link);
  store.search("tea");
  store.open(hit("m"));
  expect(asked).toEqual([]);
  store.subscribe(() => {});
  expect(asked).toEqual(["find:tea:", "past:m:around"]);
  send({
    kind: "found",
    query: "tea",
    before: null,
    found: found(["a"], null),
  });
  send({ kind: "again" });
  expect(asked).toEqual(["find:tea:", "past:m:around", "past:m:around"]);
});

test("an opened past conversation waits or shows PC away until its lines arrive", () => {
  const { link, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  expect(arrivedPast(store.snapshot().opened)).toBeNull();
  expect(arrival(arrivedPast(store.snapshot().opened), "open")).toEqual({
    kind: "waiting",
  });
  expect(arrival(arrivedPast(store.snapshot().opened), "lost")).toEqual({
    kind: "away",
  });

  store.open(hit("m"));
  expect(arrivedPast(store.snapshot().opened)).toBeNull();
  expect(arrival(arrivedPast(store.snapshot().opened), "open")).toEqual({
    kind: "waiting",
  });
  expect(arrival(arrivedPast(store.snapshot().opened), "lost")).toEqual({
    kind: "away",
  });

  send({
    kind: "past",
    id: "m",
    toward: "around",
    run: { lines: [said("m")], older: null, newer: null, failed: null },
  });
  const arrived = arrivedPast(store.snapshot().opened);
  expect(arrived?.lines.map((one) => one.id)).toEqual(["m"]);
  expect(arrived).not.toBeNull();
  if (arrived !== null) {
    expect(arrival(arrived, "lost")).toEqual({
      kind: "here",
      value: arrived,
      away: true,
    });
  }

  store.open(hit("n"));
  expect(arrivedPast(store.snapshot().opened)).toBeNull();
});

test("a search without hits yet waits or shows PC away until answered, while keeping hits shown when refined", () => {
  const { link, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  store.search("tea");
  expect(arrivedFind(store.snapshot().looked)).toBeNull();
  expect(arrival(arrivedFind(store.snapshot().looked), "open")).toEqual({
    kind: "waiting",
  });
  expect(arrival(arrivedFind(store.snapshot().looked), "lost")).toEqual({
    kind: "away",
  });

  send({
    kind: "found",
    query: "tea",
    before: null,
    found: found(["a"], null),
  });
  const first = arrivedFind(store.snapshot().looked);
  expect(first?.hits.map((one) => one.record)).toEqual(["a"]);

  store.search("tea cup");
  expect(
    arrivedFind(store.snapshot().looked)?.hits.map((one) => one.record),
  ).toEqual(["a"]);

  store.search("");
  store.search("milk");
  expect(arrivedFind(store.snapshot().looked)).toBeNull();
  expect(arrival(arrivedFind(store.snapshot().looked), "lost")).toEqual({
    kind: "away",
  });
});

test("asking older and newer together keeps each side from asking twice", () => {
  const { link, said: asked, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  store.open(hit("m"));
  send({
    kind: "past",
    id: "m",
    toward: "around",
    run: {
      lines: [said("l"), said("m"), said("n")],
      older: "l",
      newer: "n",
      failed: null,
    },
  });
  store.older();
  store.newer();
  store.older();
  store.newer();
  expect(asked).toEqual(["past:m:around", "past:l:before", "past:n:after"]);
  send({
    kind: "past",
    id: "l",
    toward: "before",
    run: { lines: [said("k")], older: "k", newer: null, failed: null },
  });
  store.older();
  store.newer();
  expect(asked).toEqual([
    "past:m:around",
    "past:l:before",
    "past:n:after",
    "past:k:before",
  ]);
});

test("growing a past conversation does not block loading more search hits at the same record", () => {
  const { link, said: asked, send } = finding();
  const store = findStore(link);
  store.subscribe(() => {});
  store.search("tea");
  send({
    kind: "found",
    query: "tea",
    before: null,
    found: found(["c", "b"], "b"),
  });
  store.open(hit("c"));
  send({
    kind: "past",
    id: "c",
    toward: "around",
    run: {
      lines: [said("b"), said("c")],
      older: "b",
      newer: null,
      failed: null,
    },
  });
  store.older();
  store.more();
  expect(asked).toEqual([
    "find:tea:",
    "past:c:around",
    "past:b:before",
    "find:tea:b",
  ]);
});
