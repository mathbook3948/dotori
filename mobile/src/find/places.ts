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

function foundIn(said: string, words: readonly string[]): ReadonlySet<number> {
  const found = new Set<number>();
  for (const word of words) {
    let at = said.indexOf(word);
    while (at >= 0) {
      const end = at + word.length;
      for (let one = at; one < end; one += 1) {
        found.add(one);
      }
      at = said.indexOf(word, end);
    }
  }
  return found;
}

export function placesOf(text: string, query: string): readonly Mark[] {
  const words = query.toLowerCase().split(/\s+/u).filter(Boolean);
  if (words.length === 0) {
    return [];
  }
  const letters = lettersOf(text);
  const found = foundIn(Array.from(text, lowOf).join(""), words);
  const inside = letters.map(({ at, size }) =>
    size === 0
      ? found.has(at - 1) && found.has(at)
      : found.has(at) || found.has(at + size - 1),
  );
  const firsts = letters.filter((_, nth) => inside[nth] && !inside[nth - 1]);
  const afters = letters.filter((_, nth) => !inside[nth] && inside[nth - 1]);
  return firsts.map(({ from }, nth) => ({
    from,
    to: afters[nth]?.from ?? text.length,
  }));
}
