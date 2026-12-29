export const START_PULL = 12;
export const STAY_STILL = 10;
export const HOLD_MS = 320;

const GIVE = 0.55;
export const REPLY_REACH = 64;
const REMOVE_SHARE = 0.5;

export type Pulling = "owner" | "assistant" | "routine";

export function reachOf(shape: Pulling, width: number): number {
  return shape === "routine"
    ? Math.max(REPLY_REACH, width * REMOVE_SHARE)
    : REPLY_REACH;
}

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
