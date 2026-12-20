export const JOINER = "\u2060";

const SYLLABLE_BEFORE_SYLLABLE = /([\uAC00-\uD7A3])(?=[\uAC00-\uD7A3])/gu;

export function keptTogether(text: string): string {
  return text.replace(SYLLABLE_BEFORE_SYLLABLE, `$1${JOINER}`);
}
