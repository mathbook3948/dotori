import type { Phase } from "./store";

const CODE = /^dotori:\/\/[^#\s]+#\S+$/;

const LINK = /^https?:\/\/[^#\s]+#[\w-]{64}$/;

export const CONNECT = "/connect";
export const HOME = "/";
export const SCAN = "/scan";

export function invited(path: string): string | null {
  const said = path.trim();
  return CODE.test(said) ? said : null;
}

export function invitedByLink(url: string): string | null {
  return LINK.test(url) ? url : null;
}

export function screenFor(phase: Exclude<Phase, "starting">): string {
  return phase === "unpaired" || phase === "stuck" ? HOME : CONNECT;
}
