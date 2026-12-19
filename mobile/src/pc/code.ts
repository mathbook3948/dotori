import type { Phase } from "./store";

const CODE = /^dotori:\/\/[^#\s]+#\S+$/;

export const CONNECT = "/connect";
export const HOME = "/";
export const SCAN = "/scan";

export function invited(path: string): string | null {
  const said = path.trim();
  return CODE.test(said) ? said : null;
}

export function screenFor(phase: Exclude<Phase, "starting">): string {
  return phase === "unpaired" || phase === "stuck" ? HOME : CONNECT;
}
