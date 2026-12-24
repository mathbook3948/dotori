import type { SentFile } from "../link/link";
import type { Draft, Seen } from "./store";

export const CLOSER = 2.5;
const BESIDE_FROM = 48;
const LEAVE_FROM = 96;

type Moved = { readonly x: number; readonly y: number };

export function besideBy(moved: Moved): number {
  if (
    Math.abs(moved.x) < BESIDE_FROM ||
    Math.abs(moved.x) < Math.abs(moved.y)
  ) {
    return 0;
  }
  return moved.x < 0 ? 1 : -1;
}

export function leaves(moved: Moved): boolean {
  return moved.y >= LEAVE_FROM && moved.y > Math.abs(moved.x);
}

export function seenAmong(
  files: readonly SentFile[],
  pictures: ReadonlyMap<string, string>,
): readonly Seen[] {
  return files.flatMap((file) => {
    const uri = pictures.get(file.id);
    return uri === undefined ? [] : [{ id: file.id, name: file.name, uri }];
  });
}

export function seenWaiting(drafts: readonly Draft[]): readonly Seen[] {
  return drafts.flatMap((draft) =>
    draft.image ? [{ id: draft.id, name: draft.name, uri: draft.uri }] : [],
  );
}
