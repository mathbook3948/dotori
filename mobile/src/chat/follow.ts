import type { Line, Quote } from "../link/link";
import { quotedLine } from "./quote";
import type { Item } from "./store";

export const AWAY_FROM_LATEST = 240;
export const FOLLOW_SLACK = 48;
export const SHOWN_FIRST = 60;
export const SHOWN_MORE = 60;
const LEAST_ROW = 32;

export type ScrollTrack = {
  following: boolean;
  steered: boolean;
  owed: boolean;
  mayCoast: boolean;
  contentHeight: number;
  viewHeight: number;
  offset: number;
  settled: boolean;
  marked: string;
  loading: boolean;
  seeking: string | null;
  recorded: number;
  reseated: number;
  aimed: boolean;
};

export type ScrollPort = {
  readonly scrollToOffset: (offset: number, animated: boolean) => void;
  readonly scrollToIndex: (index: number) => void;
  readonly showLatest: (far: boolean) => void;
  readonly setAway: (far: boolean) => void;
  readonly arrived: () => void;
  readonly setTop: (id: string | null) => void;
};

export type ScrollMetrics = {
  readonly offsetY: number;
  readonly contentHeight: number;
  readonly viewHeight: number;
};

export function createTrack(): ScrollTrack {
  return {
    following: true,
    steered: false,
    owed: false,
    mayCoast: false,
    contentHeight: 0,
    viewHeight: 0,
    offset: Number.POSITIVE_INFINITY,
    settled: false,
    marked: "",
    loading: false,
    seeking: null,
    recorded: 0,
    reseated: 0,
    aimed: false,
  };
}

export function shownFirst(height: number): number {
  return Math.min(SHOWN_FIRST, Math.ceil(height / LEAST_ROW));
}

export function topAfter(
  items: readonly Item[],
  top: string | null,
  first: number,
): string | null {
  const at = items.findIndex((item) => item.id === top);
  const near = at >= 0 && items.length - at <= SHOWN_FIRST + SHOWN_MORE;
  return near ? top : (items[Math.max(0, items.length - first)]?.id ?? null);
}

export function sliceItems(
  items: readonly Item[],
  top: string | null,
  first: number,
): { readonly from: number; readonly shownItems: readonly Item[] } {
  const kept = top === null ? -1 : items.findIndex((item) => item.id === top);
  const from = kept >= 0 ? kept : Math.max(0, items.length - first);
  return {
    from,
    shownItems: from === 0 ? items : items.slice(from),
  };
}

export function scrollEnd(
  track: ScrollTrack,
  port: ScrollPort,
  animated: boolean,
): void {
  const end = Math.max(0, track.contentHeight - track.viewHeight);
  if (animated) {
    track.mayCoast = false;
  } else {
    track.offset = end;
  }
  port.scrollToOffset(end, animated);
}

export function handleScroll(
  track: ScrollTrack,
  port: ScrollPort,
  metrics: ScrollMetrics,
  record: number,
): void {
  track.offset = metrics.offsetY;
  const left = metrics.contentHeight - metrics.viewHeight - metrics.offsetY;
  if (track.reseated !== record) {
    track.reseated = record;
    if (track.following && !track.steered && left > FOLLOW_SLACK) {
      scrollEnd(track, port, false);
      return;
    }
  }
  if (left <= FOLLOW_SLACK) {
    track.following = true;
  } else if (track.steered) {
    track.following = false;
  }
  const far = left > AWAY_FROM_LATEST;
  if (far !== track.aimed) {
    track.aimed = far;
    port.showLatest(far);
  }
  port.setAway(far);
}

function followEnd(
  track: ScrollTrack,
  port: ScrollPort,
  animated: boolean,
): void {
  if (track.steered) {
    track.owed = true;
  } else {
    scrollEnd(track, port, animated);
  }
}

function settleOwed(track: ScrollTrack, port: ScrollPort): void {
  if (track.owed) {
    track.owed = false;
    const end = track.contentHeight - track.viewHeight;
    if (track.following && track.offset < end - FOLLOW_SLACK) {
      scrollEnd(track, port, true);
    }
  }
}

export function beginSteer(track: ScrollTrack): void {
  track.steered = true;
  track.mayCoast = false;
}

export function endDrag(track: ScrollTrack, port: ScrollPort): void {
  track.steered = false;
  track.mayCoast = true;
  settleOwed(track, port);
}

export function beginCoast(track: ScrollTrack): void {
  if (track.mayCoast) {
    track.mayCoast = false;
    track.steered = true;
  }
}

export function endSteer(track: ScrollTrack, port: ScrollPort): void {
  track.steered = false;
  track.mayCoast = false;
  settleOwed(track, port);
}

export function seekNow(
  track: ScrollTrack,
  port: ScrollPort,
  shownItems: readonly Item[],
): void {
  const id = track.seeking;
  const index = shownItems.findIndex((item) => item.id === id);
  if (id !== null && index >= 0) {
    track.seeking = null;
    port.scrollToIndex(index);
  }
}

function trySettle(
  track: ScrollTrack,
  port: ScrollPort,
  shownItems: readonly Item[],
  over: number,
  under: number,
  top: string | null,
): void {
  if (
    !track.settled &&
    shownItems.length > 0 &&
    over > 0 &&
    under > 0 &&
    track.contentHeight > 0 &&
    track.viewHeight > 0
  ) {
    scrollEnd(track, port, false);
    track.settled = true;
    if (top === null) {
      port.setTop(shownItems[0]?.id ?? null);
    }
    port.arrived();
  }
}

export function handleContentSize(
  track: ScrollTrack,
  port: ScrollPort,
  height: number,
  shownItems: readonly Item[],
  thinking: boolean,
  record: number,
  over: number,
  under: number,
  top: string | null,
): void {
  const before = track.contentHeight;
  track.contentHeight = height;
  const mark = `${shownItems.at(-1)?.id ?? ""}|${String(thinking)}`;
  const caught = record !== track.recorded;
  track.recorded = record;
  track.reseated = record;
  const arrived = track.settled && !caught && mark !== track.marked;
  track.marked = mark;
  if (shownItems.length === 0) {
    track.settled = false;
    track.offset = Number.POSITIVE_INFINITY;
    port.setTop(null);
    if (over > 0 && under > 0) {
      port.arrived();
    }
    return;
  }
  const loaded = track.loading;
  track.loading = false;
  if (!loaded && track.following) {
    followEnd(track, port, arrived && height > before);
  }
  seekNow(track, port, shownItems);
  trySettle(track, port, shownItems, over, under, top);
}

export function handleResize(
  track: ScrollTrack,
  port: ScrollPort,
  height: number,
  shownItems: readonly Item[],
  over: number,
  under: number,
  top: string | null,
): void {
  track.viewHeight = height;
  if (track.following) {
    followEnd(track, port, false);
  }
  trySettle(track, port, shownItems, over, under, top);
}

export function mayLoadOlder(track: ScrollTrack): boolean {
  return (
    track.aimed || track.contentHeight - track.viewHeight <= AWAY_FROM_LATEST
  );
}

export function loadOlder(
  track: ScrollTrack,
  port: ScrollPort,
  items: readonly Item[],
  from: number,
  { atOnce, ahead }: { readonly atOnce: number; readonly ahead: number },
): void {
  if (
    !track.settled ||
    from === 0 ||
    track.loading ||
    track.offset > track.viewHeight * ahead
  ) {
    return;
  }
  track.loading = true;
  port.setTop(items[Math.max(0, from - atOnce)]?.id ?? null);
}

export function jumpToLatest(track: ScrollTrack, port: ScrollPort): void {
  track.following = true;
  scrollEnd(track, port, true);
}

export function jumpToItem(
  track: ScrollTrack,
  port: ScrollPort,
  items: readonly Item[],
  shownItems: readonly Item[],
  from: number,
  id: string,
): void {
  const index = items.findIndex((item) => item.id === id);
  if (index < 0) {
    return;
  }
  track.following = false;
  track.seeking = id;
  if (index < from) {
    port.setTop(items[Math.max(0, index - SHOWN_MORE)]?.id ?? null);
  } else {
    seekNow(track, port, shownItems);
  }
}

export function jumpToQuoted(
  track: ScrollTrack,
  port: ScrollPort,
  lines: readonly Line[],
  items: readonly Item[],
  shownItems: readonly Item[],
  from: number,
  quote: Quote,
  onSeek: (id: string) => void,
): void {
  const target = quotedLine(lines, quote);
  if (target !== undefined && items.some((item) => item.id === target.id)) {
    onSeek(target.id);
    jumpToItem(track, port, items, shownItems, from, target.id);
  }
}
