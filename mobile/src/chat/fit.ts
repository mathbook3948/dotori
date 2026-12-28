export type Fit = { readonly key: string; readonly widest: number };

export type Drawn = {
  readonly left: number;
  readonly top: number;
  readonly width: number;
};

const ROUNDED_OFF = 1;

function widestOf(drawn: readonly Drawn[]): number | null {
  const rows = new Set(drawn.map((part) => Math.round(part.top)));
  if (rows.size < 2) {
    return null;
  }
  const left = Math.min(...drawn.map((part) => part.left));
  const right = Math.max(...drawn.map((part) => part.left + part.width));
  return Math.ceil(right - left);
}

export function fitOf(key: string, drawn: readonly Drawn[]): Fit | null {
  const widest = widestOf(drawn);
  return widest === null ? null : { key, widest };
}

export function fitOfBoxes(drawn: readonly Drawn[]): number | null {
  const widest = widestOf(drawn);
  return widest === null ? null : widest + ROUNDED_OFF;
}
