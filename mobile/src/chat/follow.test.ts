import { expect, test } from "bun:test";
import type { Line } from "../link/link";
import type { Item } from "./store";
import {
  SHOWN_FIRST,
  beginSteer,
  createTrack,
  endDrag,
  handleContentSize,
  handleResize,
  handleScroll,
  jumpToLatest,
  jumpToQuoted,
  loadOlder,
  mayLoadOlder,
  shownFirst,
  sliceItems,
  topAfter,
  type ScrollPort,
} from "./follow";

function lineOf(id: string, at: number, text = id): Line {
  return {
    id,
    speaker: "owner",
    text,
    at,
    blocks: [],
    files: [],
    quote: null,
    origin: null,
  };
}

function itemsOf(count: number): Item[] {
  return Array.from({ length: count }, (_, index) => {
    const id = `l${String(index + 1)}`;
    return { kind: "line", id, head: null, line: lineOf(id, index + 1) };
  });
}

function spyPort() {
  const offsets: { readonly offset: number; readonly animated: boolean }[] = [];
  const indexed: number[] = [];
  const latest: boolean[] = [];
  const away: boolean[] = [];
  const arrivals: true[] = [];
  const tops: (string | null)[] = [];
  const port: ScrollPort = {
    scrollToOffset: (offset, animated) => offsets.push({ offset, animated }),
    scrollToIndex: (index) => indexed.push(index),
    showLatest: (far) => latest.push(far),
    setAway: (far) => away.push(far),
    arrived: () => arrivals.push(true),
    setTop: (id) => tops.push(id),
  };
  return { port, offsets, indexed, latest, away, arrivals, tops };
}

test("initial layout and content size settle at the end and reveal the list", () => {
  const track = createTrack();
  const spy = spyPort();
  const items = itemsOf(3);

  handleResize(track, spy.port, 500, items, 60, 80, null);
  handleContentSize(track, spy.port, 900, items, false, 1, 60, 80, null);

  expect(track.settled).toBe(true);
  expect(spy.arrivals).toHaveLength(1);
  expect(spy.tops).toEqual(["l1"]);
  expect(spy.offsets.at(-1)).toEqual({ offset: 400, animated: false });
});

test("scrolling away while steering pauses follow until jumping to latest", () => {
  const track = createTrack();
  const spy = spyPort();
  const items = itemsOf(3);

  handleResize(track, spy.port, 500, items, 60, 80, null);
  handleContentSize(track, spy.port, 1200, items, false, 1, 60, 80, "l1");
  beginSteer(track);
  handleScroll(
    track,
    spy.port,
    { offsetY: 100, contentHeight: 1200, viewHeight: 500 },
    1,
  );

  expect(track.following).toBe(false);
  expect(spy.latest).toEqual([true]);
  expect(spy.away).toEqual([true]);

  jumpToLatest(track, spy.port);
  expect(track.following).toBe(true);
  expect(spy.offsets.at(-1)).toEqual({ offset: 700, animated: true });
});

test("new content while the finger holds the list catches up once released", () => {
  const track = createTrack();
  const spy = spyPort();
  const items = itemsOf(3);

  handleResize(track, spy.port, 500, items, 60, 80, null);
  handleContentSize(track, spy.port, 900, items, false, 1, 60, 80, "l1");
  const before = spy.offsets.length;

  beginSteer(track);
  handleContentSize(track, spy.port, 1100, itemsOf(4), false, 1, 60, 80, "l1");
  expect(spy.offsets.length).toBe(before);

  endDrag(track, spy.port);
  expect(spy.offsets.at(-1)).toEqual({ offset: 600, animated: true });
});

test("loadOlder expands the visible window and jumpToQuoted seeks into it", () => {
  const items = itemsOf(80);
  const { from, shownItems } = sliceItems(items, null, 60);
  expect(from).toBeGreaterThan(0);

  const track = createTrack();
  const spy = spyPort();
  handleResize(track, spy.port, 500, shownItems, 60, 80, null);
  handleContentSize(
    track,
    spy.port,
    2000,
    shownItems,
    false,
    1,
    60,
    80,
    shownItems[0]?.id ?? null,
  );
  track.offset = 100;

  loadOlder(track, spy.port, items, from, { atOnce: 20, ahead: 1 });
  expect(track.loading).toBe(true);
  expect(spy.tops.at(-1)).toBe("l1");

  const lines = items.flatMap((item) =>
    item.kind === "line" ? [item.line] : [],
  );
  const sought: string[] = [];
  jumpToQuoted(
    track,
    spy.port,
    lines,
    items,
    shownItems,
    from,
    { by: "owner", text: "l5", at: 5 },
    (id) => sought.push(id),
  );
  expect(sought).toEqual(["l5"]);
  expect(track.following).toBe(false);
});

test("older lines may come once the list is away from its end, or is too short to be", () => {
  const track = { ...createTrack(), contentHeight: 3000, viewHeight: 800 };
  expect(mayLoadOlder(track)).toBe(false);
  expect(mayLoadOlder({ ...track, aimed: true })).toBe(true);
  expect(mayLoadOlder({ ...track, contentHeight: 1000 })).toBe(true);
});

test("an empty conversation has arrived once the bars over and under it are measured", () => {
  const track = createTrack();
  const spy = spyPort();
  handleResize(track, spy.port, 500, [], 0, 0, null);
  handleContentSize(track, spy.port, 0, [], false, 0, 0, 0, null);
  expect(spy.arrivals).toEqual([]);
  handleContentSize(track, spy.port, 140, [], false, 0, 60, 80, null);
  expect(spy.arrivals).toHaveLength(1);
});

test("what comes below a shown conversation keeps its window, and a long absence starts it at the end", () => {
  const items = itemsOf(300);
  expect(topAfter(items, null, 60)).toBe("l241");
  expect(topAfter(items, "l200", 60)).toBe("l200");
  expect(topAfter(items, "l100", 60)).toBe("l241");
  expect(topAfter(items, "gone", 60)).toBe("l241");
});

test("a conversation opens with the lines a window can show, and never more than an opening holds", () => {
  const items = itemsOf(300);
  const first = shownFirst(852);
  expect(first).toBeGreaterThan(20);
  expect(first).toBeLessThan(SHOWN_FIRST);
  expect(sliceItems(items, null, first).shownItems).toHaveLength(first);
  expect(shownFirst(4000)).toBe(SHOWN_FIRST);
});
