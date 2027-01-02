export type Seen = {
  readonly height: number;
  readonly scale: number;
  readonly pageTop: number;
  addEventListener(kind: "resize" | "scroll", then: () => void): void;
};

export type Fit = { readonly height: number; readonly top: number };

const LEAST_KEYBOARD = 120;

export function fitOf(
  { height, scale, pageTop }: Pick<Seen, "height" | "scale" | "pageTop">,
  whole: number,
): Fit | null {
  const shown = height * scale;
  return whole - shown < LEAST_KEYBOARD
    ? null
    : { height: shown, top: scale === 1 ? pageTop : 0 };
}

export function keepFit(
  seen: Seen,
  whole: () => number,
  fit: (to: Fit | null) => void,
): void {
  function fitted() {
    fit(fitOf(seen, whole()));
  }

  seen.addEventListener("resize", fitted);
  seen.addEventListener("scroll", fitted);
}
