import { settings } from ".";

export const RUNNERS_PART = "sub_sessions";

export function sayRunner(row: string, value: string) {
  settings.set(RUNNERS_PART, row, value);
}
