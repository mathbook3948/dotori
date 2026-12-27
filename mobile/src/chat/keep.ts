export const JOINER = "\u2060";

export const BREAK = "\u200B";

const HELD_BEFORE_SYLLABLE = /([\uAC00-\uD7A3\d])(?=[\uAC00-\uD7A3])/gu;

const HELD_IN_CODE = /(\S)(?=\S)/gu;

const CODE_SEPARATORS = new Set(["/", "\\"]);

export function keptTogether(text: string): string {
  return text.replace(HELD_BEFORE_SYLLABLE, `$1${JOINER}`);
}

export function codeKeptTogether(text: string): string {
  return text.replace(HELD_IN_CODE, (held: string) =>
    CODE_SEPARATORS.has(held) ? `${held}${BREAK}` : `${held}${JOINER}`,
  );
}
