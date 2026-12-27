import { expect, test } from "bun:test";
import { plainBlocks } from "../link/blocks";
import { SAMPLE_BLOCKS } from "../link/sample";
import { CODE_PAD, drawnOf } from "./drawn";
import { codeKeptTogether, keptTogether } from "./keep";

test("words are drawn with the spaces between them", () => {
  expect(drawnOf(plainBlocks("a  b"))).toEqual([
    {
      id: "0",
      kind: "line",
      pieces: [
        {
          id: "0.0.0",
          text: "a",
          kind: "text",
          bold: false,
          italic: false,
          strike: false,
        },
        {
          id: "0.1",
          text: " ",
          kind: "text",
          bold: false,
          italic: false,
          strike: false,
        },
        {
          id: "0.2",
          text: " ",
          kind: "text",
          bold: false,
          italic: false,
          strike: false,
        },
        {
          id: "0.2.0",
          text: "b",
          kind: "text",
          bold: false,
          italic: false,
          strike: false,
        },
      ],
    },
  ]);
});

test("code wins over inline styles and keeps a little room inside its fill, and a table's head row is bold", () => {
  const drawn = drawnOf(SAMPLE_BLOCKS);
  const appointment = drawn[2];
  expect(appointment?.kind === "item" ? appointment.pieces : []).toContainEqual(
    {
      id: "2.2.0",
      text: keptTogether("치과"),
      kind: "text",
      bold: false,
      italic: true,
      strike: false,
    },
  );
  const shopping = drawn[3];
  expect(shopping?.kind === "item" ? shopping.pieces : []).toContainEqual({
    id: "3.1.0",
    text: `${CODE_PAD}${codeKeptTogether("우유")}${CODE_PAD}`,
    kind: "code",
  });
  const report = drawn[5];
  expect(report?.kind === "item" ? report.pieces : []).toContainEqual({
    id: "5.2.0",
    text: keptTogether("초안"),
    kind: "text",
    bold: false,
    italic: false,
    strike: true,
  });
  const table = drawn[7];
  const rows = table?.kind === "table" ? table.rows : [];
  expect(rows.map((row) => row.head)).toEqual([true, false, false]);
  const headPiece = rows[0]?.cells[0]?.pieces[0];
  expect(headPiece?.kind === "text" && headPiece.bold).toBe(true);
  expect(rows[1]?.cells[1]?.align).toBe("end");
});

test("a row with fewer cells than the head is filled with empty ones", () => {
  const drawn = drawnOf([
    {
      kind: "table",
      columns: ["start", "start"],
      head: [
        [
          [
            {
              text: "A",
              bold: false,
              italic: false,
              strike: false,
              code: false,
            },
          ],
        ],
        [],
      ],
      rows: [
        [
          [
            [
              {
                text: "1",
                bold: false,
                italic: false,
                strike: false,
                code: false,
              },
            ],
          ],
        ],
      ],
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
