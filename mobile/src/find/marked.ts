import type { Mark } from "../link/link";

export type Part = {
  readonly id: string;
  readonly text: string;
  readonly marked: boolean;
};

type Cut = { readonly parts: readonly Part[]; readonly at: number };

function part(text: string, from: number, to: number, marked: boolean): Part[] {
  return to > from
    ? [{ id: String(from), text: text.slice(from, to), marked }]
    : [];
}

export function marked(text: string, marks: readonly Mark[]): readonly Part[] {
  const cut = marks.reduce<Cut>(
    ({ parts, at }, mark) => {
      const from = Math.min(Math.max(mark.from, at), text.length);
      const to = Math.min(Math.max(mark.to, from), text.length);
      return {
        parts: [
          ...parts,
          ...part(text, at, from, false),
          ...part(text, from, to, true),
        ],
        at: to,
      };
    },
    { parts: [], at: 0 },
  );
  return [...cut.parts, ...part(text, cut.at, text.length, false)];
}
