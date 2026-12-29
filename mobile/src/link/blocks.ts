import type { Align, Block, Cell, Run, Word } from "./link";

const ALIGNS: ReadonlyMap<unknown, Align> = new Map([
  ["start", "start"],
  ["center", "center"],
  ["end", "end"],
]);

const PAGE = "https://";

function field(said: object, name: string): unknown {
  return name in said ? Reflect.get(said, name) : null;
}

function each<T>(list: unknown, read: (item: unknown) => T | null): T[] {
  if (!Array.isArray(list)) {
    return [];
  }
  return list.flatMap((item: unknown) => {
    const known = read(item);
    return known === null ? [] : [known];
  });
}

function runOf(run: unknown): Run | null {
  if (typeof run !== "object" || run === null) {
    return null;
  }
  const text = field(run, "text");
  const link = field(run, "link");
  if (typeof text !== "string") {
    return null;
  }
  return {
    text,
    bold: field(run, "bold") === true,
    italic: field(run, "italic") === true,
    strike: field(run, "strike") === true,
    code: field(run, "code") === true,
    link: typeof link === "string" && link.startsWith(PAGE) ? link : null,
  };
}

function wordOf(word: unknown): Word {
  return each(word, runOf);
}

function wordsOf(words: unknown): Word[] {
  return each(words, wordOf);
}

function cellsOf(cells: unknown): Cell[] {
  return each(cells, wordsOf);
}

function textOf(line: unknown): string | null {
  return typeof line === "string" ? line : null;
}

function blockOf(block: unknown): Block | null {
  if (typeof block !== "object" || block === null) {
    return null;
  }
  const words = wordsOf(field(block, "words"));
  switch (field(block, "kind")) {
    case "gap":
      return { kind: "gap" };
    case "line":
      return { kind: "line", words };
    case "heading":
      return { kind: "heading", words };
    case "item": {
      const depth = field(block, "depth");
      const mark = field(block, "mark");
      return {
        kind: "item",
        depth: typeof depth === "number" && Number.isInteger(depth) ? depth : 0,
        mark: typeof mark === "string" ? mark : "",
        words,
      };
    }
    case "code":
      return { kind: "code", lines: each(field(block, "lines"), textOf) };
    case "table":
      return {
        kind: "table",
        columns: each(
          field(block, "columns"),
          (align) => ALIGNS.get(align) ?? null,
        ),
        head: cellsOf(field(block, "head")),
        rows: each(field(block, "rows"), cellsOf),
      };
    default:
      return null;
  }
}

export function blocksOf(written: string): Block[] {
  return each(JSON.parse(written), blockOf);
}

export function plainBlocks(text: string): Block[] {
  return text.split("\n").map((line) =>
    line.trim() === ""
      ? { kind: "gap" }
      : {
          kind: "line",
          words: line.split(" ").map((word) =>
            word === ""
              ? []
              : [
                  {
                    text: word,
                    bold: false,
                    italic: false,
                    strike: false,
                    code: false,
                    link: null,
                  },
                ],
          ),
        },
  );
}
