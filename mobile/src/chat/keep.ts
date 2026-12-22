export const JOINER = "\u2060";

const HELD_BEFORE_SYLLABLE = /([\uAC00-\uD7A3\d])(?=[\uAC00-\uD7A3])/gu;

export function keptTogether(text: string): string {
  return text.replace(HELD_BEFORE_SYLLABLE, `$1${JOINER}`);
}
