import { keptTogether } from "./keep";
import type { Align, Block, Run, Word } from "../link/link";

export type Piece = {
  readonly id: string;
  readonly text: string;
  readonly bold: boolean;
  readonly italic: boolean;
  readonly strike: boolean;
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
  };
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
          },
          ...runs,
        ];
  });
}

function stretchesOf(code: string): readonly string[] {
  return (code.match(CODE_STRETCH) ?? []).filter((stretch) => stretch !== "");
}

function codeParts(code: string, id: string): Part[] {
  const stretches = stretchesOf(code);
  return stretches.map((stretch, n) => ({
    id: `${id}.${n}`,
    kind: "code",
    text: stretch.replace(/\s/gu, HELD_SPACE),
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
      ? codeParts(run.text, `${id}.${n}`)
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
  id: string,
  head: boolean,
): DrawnRow {
  return {
    id,
    head,
    cells: columns.map((align, n) => ({
      id: `${id}.${n}`,
      align,
      written: writtenOf(cells[n] ?? [], `${id}.${n}`, head),
    })),
  };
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
      case "table":
        return {
          id,
          kind: "table",
          rows: [
            rowOf(block.head, block.columns, `${id}.h`, true),
            ...block.rows.map((row, n) =>
              rowOf(row, block.columns, `${id}.${n}`, false),
            ),
          ],
        };
    }
  });
}
