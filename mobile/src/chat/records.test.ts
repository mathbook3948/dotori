import { expect, test } from "bun:test";
import type { Ask, AskRow } from "../link/link";
import {
  copied,
  fieldsOf,
  firstOf,
  foldsRecords,
  recordsOf,
  serverOf,
} from "./records";

function row(id: string, value: string, part?: AskRow["part"]): AskRow {
  return {
    id,
    label: id,
    value,
    code: false,
    ...(part === undefined ? {} : { part }),
  };
}

function ask(rows: readonly AskRow[]): Ask {
  return {
    id: 1,
    title: "asks",
    settled: "asked",
    rows,
    cut: false,
    answerable: true,
    pc: null,
  };
}

test("records split into when they were said and what, and fold under what the call is for", () => {
  const erase = ask([
    row("facts", "likes tea", "lead"),
    row("records", "2026-05-01 10:20 Me: tea\nno time here", "records"),
  ]);
  expect(recordsOf(erase)).toEqual([
    { id: "0", when: "2026-05-01 10:20", said: "Me: tea" },
    { id: "1", when: null, said: "no time here" },
  ]);
  expect(foldsRecords(erase)).toBe(true);
  expect(fieldsOf(erase)).toEqual([]);
});

test("records with nothing said over them stand open, and only the first show at once", () => {
  const erase = ask([row("records", "a\nb\nc\nd\ne\nf", "records")]);
  expect(foldsRecords(erase)).toBe(false);
  expect(firstOf(recordsOf(erase), false)).toHaveLength(5);
  expect(firstOf(recordsOf(erase), true)).toHaveLength(6);
});

test("a row with no part, as an older PC sends it, is a field", () => {
  expect(fieldsOf(ask([row("to", "mina")]))).toHaveLength(1);
});

test("a tool is told apart from its server", () => {
  expect(serverOf("mail send message")).toEqual(["mail", "send message"]);
  expect(serverOf("send")).toEqual(["", "send"]);
});

test("a card is copied with all that came of its call", () => {
  expect(copied(null)).toBe("");
  expect(
    copied({
      note: null,
      said: "done",
      body: [],
      outputs: [
        { id: "0", label: "out", text: "one" },
        { id: "1", label: "err", text: " " },
      ],
    }),
  ).toBe("done\n\none");
});
