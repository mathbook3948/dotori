import type { Phase } from "../pc/store";

export type Arrival<T> =
  | { readonly kind: "waiting" }
  | { readonly kind: "away" }
  | { readonly kind: "here"; readonly value: T; readonly away: boolean };

export function cutOff(phase: Phase): boolean {
  return phase === "lost" || phase === "stuck" || phase === "unpaired";
}

export function arrival<T>(value: T | null, phase: Phase): Arrival<T> {
  const away = cutOff(phase);
  if (value !== null) {
    return { kind: "here", value, away };
  }
  return away ? { kind: "away" } : { kind: "waiting" };
}
