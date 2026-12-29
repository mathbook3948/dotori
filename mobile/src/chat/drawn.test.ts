import { expect, test } from "bun:test";
import type { Run, Word } from "../link/link";
import { plainBlocks } from "../link/blocks";
import {
  SAMPLE_BLOCKS,
  SAMPLE_LINK_BLOCKS,
  SAMPLE_LINK_PAGE,
  sampleTyped,
} from "../link/sample";
import { drawnOf, isOneLine, typedOf, type Written } from "./drawn";
import { keptTogether } from "./keep";

test("words are drawn with the spaces between them", () => {
  expect(drawnOf(plainBlocks("a  b"))).toEqual([
    {
      id: "0",
      kind: "line",
      written: {
        kind: "flow",
        pieces: [
          {
            id: "0.0.0",
            text: "a",
            bold: false,
            italic: false,
            strike: false,
            link: null,
          },
          {
            id: "0.1",
            text: " ",
            bold: false,
            italic: false,
            strike: false,
            link: null,
          },
          {
            id: "0.2",
            text: " ",
            bold: false,
            italic: false,
            strike: false,
            link: null,
          },
          {
            id: "0.2.0",
            text: "b",
            bold: false,
            italic: false,
            strike: false,
            link: null,
          },
        ],
      },
    },
  ]);
});

function run(text: string, code = false): Run {
  return { text, bold: false, italic: false, strike: false, code, link: null };
}

function units(words: readonly Word[]): string[] {
  const drawn = drawnOf([{ kind: "line", words }])[0];
  if (drawn?.kind !== "line" || drawn.written.kind !== "units") {
    return [];
  }
  return drawn.written.units.map((unit) =>
    unit.parts
      .map((part) =>
        part.kind === "code"
          ? `${part.opens ? "[" : ""}${part.text}${part.closes ? "]" : ""}`
          : part.pieces.map((piece) => piece.text).join(""),
      )
      .join("")
      .concat(unit.spaced ? "_" : ""),
  );
}

function piecesIn(written: Written | null) {
  return written?.kind === "flow" ? written.pieces : [];
}

test("what is joined to code stays on its row, and only real spaces leave room", () => {
  expect(units([[run("menu", true), run("a,")], [run("b")]])).toEqual([
    "[menu]a,_",
    "b",
  ]);
  expect(units([[run("("), run("a", true), run("b", true), run(")")]])).toEqual(
    ["([a][b])"],
  );
});

test("code breaks only at its spaces and after its path separators, as one fill", () => {
  expect(units([[run("C:\\Users\\<b>", true), run("a")], [run("b")]])).toEqual([
    "[C:\\",
    "Users\\",
    "<b>]a_",
    "b",
  ]);
  expect(units([[run("mise run a//b", true)]])).toEqual([
    "[mise\u00A0",
    "run\u00A0",
    "a//",
    "b]",
  ]);
  expect(units([[run("/", true)]])).toEqual(["[/]"]);
});

test("only the longest part of a unit gives way when the unit is too wide", () => {
  const longest = (word: Word) => {
    const drawn = drawnOf([{ kind: "line", words: [word] }])[0];
    return drawn?.kind === "line" && drawn.written.kind === "units"
      ? drawn.written.units.map((unit) => unit.longest)
      : [];
  };
  expect(longest([run("deadbeef", true), run("a")])).toEqual(["0.0.0.0"]);
  expect(longest([run("longer"), run("a", true)])).toEqual(["0.0.0"]);
});

test("words apart by more than one space keep their code whole", () => {
  expect(units([[run("a", true)], [], [run("b")]])).toEqual(["[a]_", "_", "b"]);
});

test("a line without code flows as text, and a table's head row is bold", () => {
  const drawn = drawnOf(SAMPLE_BLOCKS);
  const appointment = drawn[2];
  expect(
    piecesIn(appointment?.kind === "item" ? appointment.written : null),
  ).toContainEqual({
    id: "2.2.0",
    text: keptTogether("치과"),
    bold: false,
    italic: true,
    strike: false,
    link: null,
  });
  const report = drawn[5];
  expect(
    piecesIn(report?.kind === "item" ? report.written : null),
  ).toContainEqual({
    id: "5.2.0",
    text: keptTogether("초안"),
    bold: false,
    italic: false,
    strike: true,
    link: null,
  });
  const table = drawn[7];
  const rows = table?.kind === "table" ? table.rows : [];
  expect(rows.map((row) => row.head)).toEqual([true, false, false]);
  expect(piecesIn(rows[0]?.cells[0]?.written ?? null)[0]?.bold).toBe(true);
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
              link: null,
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
                link: null,
              },
            ],
          ],
        ],
      ],
    },
  ]);
  const table = drawn[0];
  const last = table?.kind === "table" ? table.rows[1]?.cells[1] : null;
  expect(last?.written).toEqual({ kind: "flow", pieces: [] });
});

test("lists deeper than two stay at the second indent", () => {
  const drawn = drawnOf([{ kind: "item", depth: 4, mark: "•", words: [] }]);
  expect(drawn[0]?.kind === "item" ? drawn[0].indent : null).toBe(2);
});

function sharesIn(...rows: readonly string[][]): readonly number[] {
  const cells = rows.map((row) =>
    row.map((text): Word[] =>
      text.split(" ").map((word) => [
        {
          text: word,
          bold: false,
          italic: false,
          strike: false,
          code: false,
          link: null,
        },
      ]),
    ),
  );
  const [head = [], ...under] = cells;
  const [table] = drawnOf([
    { kind: "table", columns: head.map(() => "start"), head, rows: under },
  ]);
  const shares =
    table?.kind === "table"
      ? table.rows.map((row) => row.cells.map((cell) => cell.share))
      : [];
  for (const row of shares) {
    expect(row).toEqual(shares[0] ?? []);
  }
  return shares[0] ?? [];
}

test("a table's columns share its width by their longest cells", () => {
  const [name = 0, price = 0] = sharesIn(
    ["이름", "값"],
    ["수목원온실", "무료"],
  );
  expect(name).toBe(5);
  expect(price).toBe(2);
});

test("emoji and rare Hanzi count as wide as Hangul", () => {
  const [emoji = 0, hanzi = 0, hangul = 0] = sharesIn(
    ["표", "표", "표"],
    ["🌿🌿🌿", "𠀀𠀀𠀀", "수목원"],
  );
  expect(emoji).toBe(hangul);
  expect(hanzi).toBe(hangul);
});

test("a long column leaves the short ones what they need", () => {
  const long = "가".repeat(60);
  const [short = 0, first = 0, second = 0] = sharesIn(["구분", long, long]);
  expect(short).toBe(2);
  expect(first).toBe(second);
  expect(first).toBeLessThan(10);
});

test("one paragraph is one line, and a list, a table or code is not", () => {
  expect(isOneLine(plainBlocks("네, 했어요."))).toBe(true);
  expect(isOneLine(SAMPLE_BLOCKS)).toBe(false);
  expect(isOneLine([{ kind: "code", lines: ["a"] }])).toBe(false);
});

test("a link runs through the spaces between its own words and no further", () => {
  const [, , item] = drawnOf(SAMPLE_LINK_BLOCKS);
  const pieces = piecesIn(item?.kind === "item" ? item.written : null);
  const linked = pieces.filter((piece) => piece.link !== null);
  expect(linked.map((piece) => piece.link)).toEqual(
    linked.map(() => SAMPLE_LINK_PAGE),
  );
  expect(linked.map((piece) => piece.text).join("")).toBe(
    keptTogether("메뉴와 예약 안내"),
  );
});

test("a typed message keeps every letter, and only its addresses are links", () => {
  const text = ` 봐\t **이거** ${SAMPLE_LINK_PAGE}\n\n끝 `;
  const pieces = typedOf(text, sampleTyped(text));
  expect(pieces.map((piece) => piece.text).join("")).toBe(keptTogether(text));
  expect(pieces.map((piece) => piece.link)).toEqual([
    null,
    SAMPLE_LINK_PAGE,
    null,
  ]);
  expect(typedOf("안녕", sampleTyped("안녕"))).toHaveLength(1);
});
