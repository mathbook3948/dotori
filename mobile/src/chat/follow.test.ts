import { expect, test } from "bun:test";
import type { Line } from "../link/link";
import type { Item } from "./store";
import {
  beginSteer,
  createTrack,
  endDrag,
  handleContentSize,
  handleResize,
  handleScroll,
  jumpToLatest,
  jumpToQuoted,
  loadOlder,
  sliceItems,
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
  const screen: boolean[] = [];
  const tops: (string | null)[] = [];
  const port: ScrollPort = {
    scrollToOffset: (offset, animated) => offsets.push({ offset, animated }),
    scrollToIndex: (index) => indexed.push(index),
    showLatest: (far) => latest.push(far),
    setAway: (far) => away.push(far),
    setOnScreen: (shown) => screen.push(shown),
    setTop: (id) => tops.push(id),
  };
  return { port, offsets, indexed, latest, away, screen, tops };
}

test("initial layout and content size settle at the end and reveal the list", () => {
  const track = createTrack();
  const spy = spyPort();
  const items = itemsOf(3);

  handleResize(track, spy.port, 500, items, 60, 80, null);
  handleContentSize(track, spy.port, 900, items, false, 1, 60, 80, null);

  expect(track.settled).toBe(true);
  expect(spy.screen).toEqual([true]);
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
  const { from, shownItems } = sliceItems(items, null);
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

  loadOlder(track, spy.port, items, from);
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

test("thinking shows on an empty conversation before the first line arrives", () => {
  const track = createTrack();
  const spy = spyPort();

  handleContentSize(track, spy.port, 80, [], true, 0, 0, 0, null);
  expect(spy.screen.at(-1)).toBe(false);

  handleResize(track, spy.port, 500, [], 60, 80, null);
  handleContentSize(track, spy.port, 200, [], true, 0, 60, 80, null);
  expect(spy.screen.at(-1)).toBe(true);

  handleContentSize(track, spy.port, 140, [], false, 0, 60, 80, null);
  expect(spy.screen.at(-1)).toBe(false);
});

test("switching topics while scrolled up resets follow and latest indicator", () => {
  const track = createTrack();
  const spy = spyPort();
  const items = itemsOf(4);

  handleResize(track, spy.port, 400, items, 60, 80, null);
  handleContentSize(track, spy.port, 1200, items, false, 1, 60, 80, null, null);
  track.steered = true;
  handleScroll(
    track,
    spy.port,
    { offsetY: 100, contentHeight: 1200, viewHeight: 400 },
    1,
  );
  expect(track.following).toBe(false);
  expect(track.aimed).toBe(true);
  expect(spy.away.at(-1)).toBe(true);

  const other = itemsOf(2);
  handleContentSize(
    track,
    spy.port,
    300,
    other,
    false,
    2,
    60,
    80,
    null,
    "work",
  );
  expect(track.following).toBe(true);
  expect(track.aimed).toBe(false);
  expect(spy.latest.at(-1)).toBe(false);
  expect(spy.away.at(-1)).toBe(false);
});
