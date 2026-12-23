export const START_SLIDE = 12;

const FAR = 0.4;
const FLUNG = 500;

export function slidTo(open: boolean, moved: number, wide: number): number {
  if (wide <= 0) {
    return open ? 1 : 0;
  }
  return Math.min(1, Math.max(0, (open ? 1 : 0) + moved / wide));
}

export function landsOpen(
  open: boolean,
  moved: number,
  velocity: number,
  wide: number,
): boolean {
  if (Math.abs(velocity) >= FLUNG) {
    return velocity > 0;
  }
  const shown = slidTo(open, moved, wide);
  return open ? shown > 1 - FAR : shown >= FAR;
}
