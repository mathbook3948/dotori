import type { Came, Ask, AskPart, AskRow } from "../link/link";

const FIRST = 5;
const STAMPED = /^(\d{4}-\d\d-\d\d \d\d:\d\d)\s*(.*)$/u;

export type AskRecord = {
  readonly id: string;
  readonly when: string | null;
  readonly said: string;
};

const NAMED: ReadonlySet<AskPart | undefined> = new Set([
  "name",
  "code_name",
  "about",
]);

function rowsOf(ask: Ask, part: AskPart): readonly AskRow[] {
  return ask.rows.filter((row) => row.part === part);
}

export function toolOf(ask: Ask): readonly AskRow[] {
  return rowsOf(ask, "tool");
}

export function leadOf(ask: Ask): readonly AskRow[] {
  return rowsOf(ask, "lead");
}

export function namedOf(ask: Ask): readonly AskRow[] {
  return ask.rows.filter((row) => NAMED.has(row.part));
}

export function isPaths(row: AskRow): boolean {
  return row.part === "paths";
}

export function fieldsOf(ask: Ask): readonly AskRow[] {
  return ask.rows.filter((row) => row.part === undefined || isPaths(row));
}

export function recordsOf(ask: Ask): readonly AskRecord[] {
  return rowsOf(ask, "records")
    .flatMap((row) => row.value.split("\n"))
    .filter((line) => line !== "")
    .map((line, at) => {
      const [, when = null, said = line] = STAMPED.exec(line) ?? [];
      return { id: String(at), when, said };
    });
}

export function firstOf(
  records: readonly AskRecord[],
  whole: boolean,
): readonly AskRecord[] {
  return whole ? records : records.slice(0, FIRST);
}

export function foldsRecords(ask: Ask): boolean {
  return leadOf(ask).length > 0 && recordsOf(ask).length > 0;
}

export function serverOf(tool: string): readonly [string, string] {
  const at = tool.indexOf(" ");
  return at < 0 ? ["", tool] : [tool.slice(0, at), tool.slice(at + 1)];
}

export function copied(came: Came | null): string {
  return came === null
    ? ""
    : [came.said, ...came.outputs.map((output) => output.text)]
        .filter((text) => text.trim() !== "")
        .join("\n\n");
}
