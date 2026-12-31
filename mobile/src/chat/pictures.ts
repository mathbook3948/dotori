import { isImage } from "../attach/names";
import type { SentFile } from "../link/link";
import { tokens } from "../theme.gen";
import type { Draft, Seen } from "./store";

export const CLOSER = 2.5;

export function shownWidth(ratio: number): number {
  return Math.min(
    tokens.size["attachment-sent-wide"],
    Math.max(tokens.size.attachment, tokens.size["attachment-sent"] * ratio),
  );
}

export type Room = "small" | "large" | "tile";

export function sizeAmong(files: readonly SentFile[]): Room {
  return files.filter((file) => isImage(file.name)).length > 1
    ? "tile"
    : "large";
}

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

export type Drag = "none" | "rest" | "closer";

export type DragEnd =
  | { readonly kind: "stay" }
  | { readonly kind: "settle" }
  | { readonly kind: "leave" }
  | { readonly kind: "beside"; readonly by: number };

export function leaves(moved: Moved): boolean {
  return moved.y >= LEAVE_FROM && moved.y > Math.abs(moved.x);
}

export function dragStart(zoom: number, pinching: boolean): Drag {
  if (pinching) {
    return "none";
  }
  return zoom > 1 ? "closer" : "rest";
}

export function dragEnd(
  drag: Drag,
  zoom: number,
  moved: Moved,
  canceled: boolean,
): DragEnd {
  if (drag !== "rest" || zoom > 1) {
    return { kind: "stay" };
  }
  if (canceled) {
    return { kind: "settle" };
  }
  if (leaves(moved)) {
    return { kind: "leave" };
  }
  const by = besideBy(moved);
  return by === 0 ? { kind: "settle" } : { kind: "beside", by };
}

export function seenAmong(
  files: readonly SentFile[],
  pictures: ReadonlyMap<string, string>,
): readonly Seen[] {
  return files.flatMap((file) => {
    const uri = pictures.get(file.id);
    return uri === undefined || !isImage(file.name)
      ? []
      : [{ id: file.id, name: file.name, uri }];
  });
}

export function seenWaiting(drafts: readonly Draft[]): readonly Seen[] {
  return drafts.flatMap((draft) =>
    draft.image ? [{ id: draft.id, name: draft.name, uri: draft.uri }] : [],
  );
}
