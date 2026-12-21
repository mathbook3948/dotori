export const START_PULL = 12;
export const STAY_STILL = 10;

const GIVE = 0.55;

export function pulledTo(moved: number, reach: number): number {
  const left = Math.max(0, -moved);
  if (left <= reach) {
    return left === 0 ? 0 : -left;
  }
  const over = (left - reach) / reach;
  return -(reach + reach * (1 - 1 / (over * GIVE + 1)));
}

export function isPast(pulled: number, reach: number): boolean {
  return pulled <= -reach;
}

export function shownBy(pulled: number, reach: number): number {
  return Math.min(1, Math.max(0, -pulled / reach));
}
