import { codeKeptTogether, keptTogether } from "./keep";
import type { Align, Block, Word } from "../link/link";

export type Piece =
  | {
      readonly id: string;
      readonly text: string;
      readonly kind: "code";
    }
  | {
      readonly id: string;
      readonly text: string;
      readonly kind: "text";
      readonly bold: boolean;
      readonly italic: boolean;
      readonly strike: boolean;
    };

export type Indent = 0 | 1 | 2;

export type DrawnCell = {
  readonly id: string;
  readonly align: Align;
  readonly pieces: readonly Piece[];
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
      readonly pieces: readonly Piece[];
    }
  | {
      readonly id: string;
      readonly kind: "item";
      readonly indent: Indent;
      readonly mark: string;
      readonly pieces: readonly Piece[];
    }
  | { readonly id: string; readonly kind: "code"; readonly text: string }
  | {
      readonly id: string;
      readonly kind: "table";
      readonly rows: readonly DrawnRow[];
    };

const SPACE = " ";

export const CODE_PAD = "\u202F";

function piecesOf(words: readonly Word[], id: string, bold = false): Piece[] {
  return words.flatMap((word, at) => {
    const runs: Piece[] = word.map((run, n) =>
      run.code
        ? {
            id: `${id}.${at}.${n}`,
            text: `${CODE_PAD}${codeKeptTogether(run.text)}${CODE_PAD}`,
            kind: "code",
          }
        : {
            id: `${id}.${at}.${n}`,
            text: keptTogether(run.text),
            kind: "text",
            bold: bold || run.bold,
            italic: run.italic,
            strike: run.strike,
          },
    );
    return at === 0
      ? runs
      : [
          {
            id: `${id}.${at}`,
            text: SPACE,
            kind: "text",
            bold: false,
            italic: false,
            strike: false,
          } satisfies Piece,
          ...runs,
        ];
  });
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
      pieces: piecesOf(cells[n] ?? [], `${id}.${n}`, head),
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
        return { id, kind: block.kind, pieces: piecesOf(block.words, id) };
      case "item":
        return {
          id,
          kind: "item",
          indent: indentOf(block.depth),
          mark: block.mark,
          pieces: piecesOf(block.words, id),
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
