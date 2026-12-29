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
          {
            text: "a",
            bold: false,
            italic: false,
            strike: false,
            code: false,
            link: null,
          },
          {
            text: "b",
            bold: false,
            italic: true,
            strike: true,
            code: false,
            link: null,
          },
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
        [
          {
            text: "a",
            bold: false,
            italic: false,
            strike: false,
            code: false,
            link: null,
          },
        ],
      ],
    },
    { kind: "gap" },
    {
      kind: "line",
      words: [
        [
          {
            text: "b",
            bold: false,
            italic: false,
            strike: false,
            code: false,
            link: null,
          },
        ],
        [
          {
            text: "c",
            bold: false,
            italic: false,
            strike: false,
            code: false,
            link: null,
          },
        ],
      ],
    },
  ]);
});

test("only a web page is kept as a link", () => {
  const read = (link: unknown) =>
    blocksOf(
      JSON.stringify([{ kind: "line", words: [[{ text: "a", link }]] }]),
    ).flatMap((block) =>
      block.kind === "line" ? block.words.flat().map((run) => run.link) : [],
    );
  expect(read("https://example.com")).toEqual(["https://example.com"]);
  expect(read("http://localhost:3000")).toEqual(["http://localhost:3000"]);
  expect(read("file:///a")).toEqual([null]);
  expect(read("tel:112")).toEqual([null]);
});
