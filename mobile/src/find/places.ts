import { JOINER } from "../chat/keep";
import type { Mark } from "../link/link";

type Letter = {
  readonly from: number;
  readonly at: number;
  readonly size: number;
};

function lowOf(letter: string): string {
  return letter === JOINER ? "" : letter.toLowerCase();
}

function lettersOf(text: string): readonly Letter[] {
  let from = 0;
  let at = 0;
  return Array.from(text, (letter) => {
    const place = { from, at, size: lowOf(letter).length };
    from += letter.length;
    at += place.size;
    return place;
  });
}

function startsOf(said: string, word: string, after = 0): readonly number[] {
  const at = said.indexOf(word, after);
  return at < 0 ? [] : [at, ...startsOf(said, word, at + word.length)];
}

function joined(places: readonly Mark[]): readonly Mark[] {
  return places.reduce<readonly Mark[]>((kept, next) => {
    const last = kept.at(-1);
    return last?.to === next.from
      ? [...kept.slice(0, -1), { from: last.from, to: next.to }]
      : [...kept, next];
  }, []);
}

export function placesOf(text: string, query: string): readonly Mark[] {
  const words = query.toLowerCase().split(/\s+/u).filter(Boolean);
  if (words.length === 0) {
    return [];
  }
  const letters = lettersOf(text);
  const said = Array.from(text, lowOf).join("");
  const found = new Set(
    words.flatMap((word) =>
      startsOf(said, word).flatMap((at) =>
        Array.from({ length: word.length }, (_, by) => at + by),
      ),
    ),
  );
  return joined(
    letters.flatMap(({ from, at, size }, nth) => {
      const inside =
        size === 0
          ? found.has(at - 1) && found.has(at)
          : found.has(at) || found.has(at + size - 1);
      return inside
        ? [{ from, to: letters[nth + 1]?.from ?? text.length }]
        : [];
    }),
  );
}
