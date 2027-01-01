const SHOWN = 8;
const MOST = 12;
const DRAWN = 40;
const COLUMNS = 40;
const COLUMNS_WIDE = 80;

const WIDE =
  /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff00-\uff60\uffe0-\uffe6]|\p{Extended_Pictographic}/u;

export type Part = { readonly id: string; readonly text: string };

function* rowEnds(text: string, columns = COLUMNS): Generator<number> {
  let taken = 0;
  let at = 0;
  let gap = 0;
  for (const letter of text) {
    if (letter === "\n") {
      yield at;
      taken = 0;
    } else {
      const room = WIDE.test(letter) ? 2 : 1;
      if (taken + room > columns) {
        const end = gap > at - columns / 2 ? gap : at;
        yield end;
        taken = at - end;
      }
      taken += room;
    }
    at += letter.length;
    if (letter === " " || letter === "\n") {
      gap = at;
    }
  }
  yield at;
}

export function firstRowsWide(text: string): string | null {
  return firstRows(text, COLUMNS_WIDE);
}

export function firstRows(text: string, columns = COLUMNS): string | null {
  const said = text.trimEnd();
  let row = 0;
  let shown = 0;
  for (const end of rowEnds(said, columns)) {
    row += 1;
    if (row === SHOWN) {
      shown = end;
    }
    if (row > MOST) {
      return said.slice(0, shown).trimEnd();
    }
  }
  return null;
}

function* cut(said: string): Generator<Part> {
  let from = 0;
  let row = 0;
  for (const end of rowEnds(said)) {
    row += 1;
    if (row % DRAWN === 0 || end === said.length) {
      yield { id: String(from), text: said.slice(from, end) };
      from = said[end] === "\n" ? end + 1 : end;
    }
  }
}

export function partsOf(text: string): readonly Part[] {
  return [...cut(text.trimEnd())];
}
