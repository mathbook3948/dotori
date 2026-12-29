import { SPACE_EM } from "../font";
import { keptTogether } from "./keep";
import type { Align, Block, Run, Word } from "../link/link";

export type Piece = {
  readonly id: string;
  readonly text: string;
  readonly bold: boolean;
  readonly italic: boolean;
  readonly strike: boolean;
  readonly link: string | null;
};

export type Part =
  | {
      readonly id: string;
      readonly kind: "text";
      readonly pieces: readonly Piece[];
    }
  | {
      readonly id: string;
      readonly kind: "code";
      readonly text: string;
      readonly link: string | null;
      readonly opens: boolean;
      readonly closes: boolean;
    };

export type Unit = {
  readonly id: string;
  readonly parts: readonly Part[];
  readonly longest: string | null;
  readonly spaced: boolean;
};

export type Written =
  | { readonly kind: "flow"; readonly pieces: readonly Piece[] }
  | {
      readonly kind: "units";
      readonly said: string;
      readonly units: readonly Unit[];
    };

export type Indent = 0 | 1 | 2;

export type DrawnCell = {
  readonly id: string;
  readonly align: Align;
  readonly share: number;
  readonly written: Written;
};

export type DrawnRow = {
  readonly id: string;
  readonly head: boolean;
  readonly cells: readonly DrawnCell[];
};

export type Drawn =
  | { readonly id: string; readonly kind: "gap" }
  | {
      readonly id: string;
      readonly kind: "line" | "heading";
      readonly written: Written;
    }
  | {
      readonly id: string;
      readonly kind: "item";
      readonly indent: Indent;
      readonly mark: string;
      readonly written: Written;
    }
  | { readonly id: string; readonly kind: "code"; readonly text: string }
  | {
      readonly id: string;
      readonly kind: "table";
      readonly rows: readonly DrawnRow[];
    };

const SPACE = " ";
const HELD_SPACE = "\u00A0";

const CODE_STRETCH = /[^\s/\\]*(?:[/\\]+|\s+|$)/gu;

function pieceOf(run: Run, id: string, bold: boolean): Piece {
  return {
    id,
    text: keptTogether(run.text),
    bold: bold || run.bold,
    italic: run.italic,
    strike: run.strike,
    link: run.link,
  };
}

function throughLink(before: Word | undefined, after: Word): string | null {
  const link = before?.at(-1)?.link ?? null;
  return link === (after[0]?.link ?? null) ? link : null;
}

function piecesOf(words: readonly Word[], id: string, bold: boolean): Piece[] {
  return words.flatMap((word, at) => {
    const runs = word.map((run, n) => pieceOf(run, `${id}.${at}.${n}`, bold));
    return at === 0
      ? runs
      : [
          {
            id: `${id}.${at}`,
            text: SPACE,
            bold: false,
            italic: false,
            strike: false,
            link: throughLink(words[at - 1], word),
          },
          ...runs,
        ];
  });
}

function stretchesOf(code: string): readonly string[] {
  return (code.match(CODE_STRETCH) ?? []).filter((stretch) => stretch !== "");
}

function codeParts(code: string, link: string | null, id: string): Part[] {
  const stretches = stretchesOf(code);
  return stretches.map((stretch, n) => ({
    id: `${id}.${n}`,
    kind: "code",
    text: stretch.replace(/\s/gu, HELD_SPACE),
    link,
    opens: n === 0,
    closes: n === stretches.length - 1,
  }));
}

function lengthOf(part: Part): number {
  return part.kind === "code"
    ? part.text.length
    : part.pieces.reduce((sum, piece) => sum + piece.text.length, 0);
}

function longestOf(parts: readonly Part[]): string | null {
  return (
    parts.reduce<Part | null>(
      (longest, part) =>
        longest === null || lengthOf(part) > lengthOf(longest) ? part : longest,
      null,
    )?.id ?? null
  );
}

function unitOf(id: string, parts: readonly Part[], spaced: boolean): Unit {
  return { id, parts, longest: longestOf(parts), spaced };
}

function unitsOf(word: Word, id: string, bold: boolean, last: boolean): Unit[] {
  const parts = word.flatMap((run, n): Part[] =>
    run.code
      ? codeParts(run.text, run.link, `${id}.${n}`)
      : [
          {
            id: `${id}.${n}`,
            kind: "text",
            pieces: [pieceOf(run, `${id}.${n}`, bold)],
          },
        ],
  );
  const ends = parts.flatMap((part, n) =>
    n === parts.length - 1 || (part.kind === "code" && !part.closes)
      ? [n + 1]
      : [],
  );
  return (ends.length === 0 ? [0] : ends).map((end, n) =>
    unitOf(
      `${id}/${n}`,
      parts.slice(ends[n - 1] ?? 0, end),
      !last && end === parts.length,
    ),
  );
}

function writtenOf(words: readonly Word[], id: string, bold = false): Written {
  if (!words.some((word) => word.some((run) => run.code))) {
    return { kind: "flow", pieces: piecesOf(words, id, bold) };
  }
  return {
    kind: "units",
    said: words.map((word) => word.map((run) => run.text).join("")).join(SPACE),
    units: words.flatMap((word, at) =>
      unitsOf(word, `${id}.${at}`, bold, at === words.length - 1),
    ),
  };
}

function indentOf(depth: number): Indent {
  return depth <= 0 ? 0 : depth === 1 ? 1 : 2;
}

function rowOf(
  cells: readonly (readonly Word[])[],
  columns: readonly Align[],
  shares: readonly number[],
  id: string,
  head: boolean,
): DrawnRow {
  return {
    id,
    head,
    cells: columns.map((align, n) => ({
      id: `${id}.${n}`,
      align,
      share: shares[n] ?? 0,
      written: writtenOf(cells[n] ?? [], `${id}.${n}`, head),
    })),
  };
}

function typedPiece(text: string, link: string | null, at: number): Piece[] {
  return text === ""
    ? []
    : [
        {
          id: String(at),
          text: keptTogether(text),
          bold: false,
          italic: false,
          strike: false,
          link,
        },
      ];
}

export function typedOf(text: string, blocks: readonly Block[]): Piece[] {
  const links = blocks.flatMap((block) =>
    block.kind === "line"
      ? block.words.flatMap((word) => word.flatMap((run) => run.link ?? []))
      : [],
  );
  const { pieces, from } = links.reduce<{
    readonly pieces: readonly Piece[];
    readonly from: number;
  }>(
    ({ pieces, from }, link) => {
      const at = text.indexOf(link, from);
      return at < 0
        ? { pieces, from }
        : {
            pieces: [
              ...pieces,
              ...typedPiece(text.slice(from, at), null, from),
              ...typedPiece(link, link, at),
            ],
            from: at + link.length,
          };
    },
    { pieces: [], from: 0 },
  );
  return [...pieces, ...typedPiece(text.slice(from), null, from)];
}

const WIDE_LETTER =
  /[\u1100-\u11FF\u2E80-\uD7FF\uF900-\uFAFF\uFF00-\uFF60\u{20000}-\u{3FFFF}]|\p{Emoji_Presentation}/u;
const NARROW_EM = 0.65;
const TABLE_EMS = 21;
const COLUMN_GAP_EMS = 1.5;

function emsOf(words: readonly Word[]): number {
  const spaces = Math.max(0, words.length - 1) * SPACE_EM;
  return words
    .flatMap((word) => word.flatMap((run) => Array.from(run.text)))
    .reduce(
      (sum, letter) => sum + (WIDE_LETTER.test(letter) ? 1 : NARROW_EM),
      spaces,
    );
}

function fairShare(wants: readonly number[], room: number): number {
  const fair = room / wants.length;
  const more = wants.filter((want) => want > fair);
  if (more.length === 0 || more.length === wants.length) {
    return fair;
  }
  const met = wants.filter((want) => want <= fair);
  return fairShare(more, room - met.reduce((sum, want) => sum + want, 0));
}

function sharesOf(
  rows: readonly (readonly (readonly Word[])[])[],
  count: number,
): number[] {
  const wants = Array.from({ length: count }, (_, column) =>
    Math.max(1, ...rows.map((row) => emsOf(row[column] ?? []))),
  );
  const room = Math.max(count, TABLE_EMS - (count - 1) * COLUMN_GAP_EMS);
  const fair = fairShare(wants, room);
  return wants.map((want) => Math.min(want, fair));
}

export function isOneLine(blocks: readonly Block[]): boolean {
  const [first, ...more] = blocks;
  return more.length === 0 && first?.kind !== "table" && first?.kind !== "code";
}

export function drawnOf(blocks: readonly Block[]): Drawn[] {
  return blocks.map((block, at): Drawn => {
    const id = String(at);
    switch (block.kind) {
      case "gap":
        return { id, kind: "gap" };
      case "line":
      case "heading":
        return { id, kind: block.kind, written: writtenOf(block.words, id) };
      case "item":
        return {
          id,
          kind: "item",
          indent: indentOf(block.depth),
          mark: block.mark,
          written: writtenOf(block.words, id),
        };
      case "code":
        return { id, kind: "code", text: block.lines.join("\n") };
      case "table": {
        const shares = sharesOf(
          [block.head, ...block.rows],
          block.columns.length,
        );
        return {
          id,
          kind: "table",
          rows: [
            rowOf(block.head, block.columns, shares, `${id}.h`, true),
            ...block.rows.map((row, n) =>
              rowOf(row, block.columns, shares, `${id}.${n}`, false),
            ),
          ],
        };
      }
    }
  });
}
