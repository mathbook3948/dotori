import { expect, test } from "bun:test";
import { plainBlocks } from "../link/blocks";
import { SAMPLE_BLOCKS } from "../link/sample";
import { CODE_PAD, drawnOf } from "./drawn";

test("words are drawn with the spaces between them", () => {
  expect(drawnOf(plainBlocks("a  b"))).toEqual([
    {
      id: "0",
      kind: "line",
      pieces: [
        { id: "0.0.0", text: "a", look: "plain" },
        { id: "0.1", text: " ", look: "plain" },
        { id: "0.2", text: " ", look: "plain" },
        { id: "0.2.0", text: "b", look: "plain" },
      ],
    },
  ]);
});

test("code wins over bold and keeps a little room inside its fill, and a table's head row is bold", () => {
  const drawn = drawnOf(SAMPLE_BLOCKS);
  const shopping = drawn[3];
  expect(shopping?.kind === "item" ? shopping.pieces : []).toContainEqual({
    id: "3.1.0",
    text: `${CODE_PAD}우유${CODE_PAD}`,
    look: "code",
  });
  const table = drawn[7];
  const rows = table?.kind === "table" ? table.rows : [];
  expect(rows.map((row) => row.head)).toEqual([true, false, false]);
  expect(rows[0]?.cells[0]?.pieces[0]?.look).toBe("bold");
  expect(rows[1]?.cells[1]?.align).toBe("end");
});

test("a row with fewer cells than the head is filled with empty ones", () => {
  const drawn = drawnOf([
    {
      kind: "table",
      columns: ["start", "start"],
      head: [[[{ text: "A", bold: false, code: false }]], []],
      rows: [[[[{ text: "1", bold: false, code: false }]]]],
    },
  ]);
  const table = drawn[0];
  const last = table?.kind === "table" ? table.rows[1]?.cells[1] : null;
  expect(last?.pieces).toEqual([]);
});

test("lists deeper than two stay at the second indent", () => {
  const drawn = drawnOf([{ kind: "item", depth: 4, mark: "•", words: [] }]);
  expect(drawn[0]?.kind === "item" ? drawn[0].indent : null).toBe(2);
});
