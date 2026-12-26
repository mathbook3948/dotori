import { expect, test } from "bun:test";
import { blocksOf, plainBlocks } from "./blocks";

test("blocks that are not what the app draws are passed over", () => {
  expect(
    blocksOf(
      JSON.stringify([
        { kind: "quote", words: [] },
        {
          kind: "line",
          words: [
            [
              { text: "a" },
              { bold: true },
              { text: "b", italic: true, strike: true },
            ],
            "b",
          ],
        },
        { kind: "item", depth: "1", words: [] },
        { kind: "table", columns: ["start", "left"], head: [], rows: [[]] },
        3,
      ]),
    ),
  ).toEqual([
    {
      kind: "line",
      words: [
        [
          { text: "a", bold: false, italic: false, strike: false, code: false },
          { text: "b", bold: false, italic: true, strike: true, code: false },
        ],
        [],
      ],
    },
    { kind: "item", depth: 0, mark: "", words: [] },
    { kind: "table", columns: ["start"], head: [], rows: [[]] },
  ]);
  expect(blocksOf("{}")).toEqual([]);
});

test("plain text keeps its lines and its blank lines", () => {
  expect(plainBlocks("a\n\nb c")).toEqual([
    {
      kind: "line",
      words: [
        [{ text: "a", bold: false, italic: false, strike: false, code: false }],
      ],
    },
    { kind: "gap" },
    {
      kind: "line",
      words: [
        [{ text: "b", bold: false, italic: false, strike: false, code: false }],
        [{ text: "c", bold: false, italic: false, strike: false, code: false }],
      ],
    },
  ]);
});
