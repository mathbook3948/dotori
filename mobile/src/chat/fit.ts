export type Fit = { readonly key: string; readonly widest: number };

export type Drawn = {
  readonly left: number;
  readonly top: number;
  readonly width: number;
};

export function fitOf(key: string, drawn: readonly Drawn[]): Fit | null {
  const rows = new Set(drawn.map((part) => Math.round(part.top)));
  if (rows.size < 2) {
    return null;
  }
  const left = Math.min(...drawn.map((part) => part.left));
  const right = Math.max(...drawn.map((part) => part.left + part.width));
  return { key, widest: Math.ceil(right - left) };
}
