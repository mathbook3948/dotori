import { expect, test } from "bun:test";
import type { Line, LinkEvent } from "../link/link";
import { UNASKED_MOST, picturesIn, sentStore, type SentStore } from "./store";

const ONE = "AAAA";

function line(id: string, ...names: string[]): Line {
  return {
    id,
    speaker: "assistant",
    origin: null,
    text: "",
    files: names.map((name) => ({ id: `/${id}/${name}`, name })),
    blocks: [],
    at: 0,
    quote: null,
  };
}

function rig(waitFor?: number) {
  const asked: string[] = [];
  const dropped: string[] = [];
  let hear: (event: LinkEvent) => void = () => {};
  let look: () => void = () => {};
  let lines: readonly Line[] = [];
  let pictures: ReadonlyMap<string, string> = new Map();
  const store = sentStore(
    {
      open(receive) {
        hear = receive;
        return () => {};
      },
      readFile(path, at) {
        asked.push(`${path}@${String(at)}`);
        return true;
      },
    },
    {
      subscribe(listener) {
        look = listener;
        return () => {};
      },
      snapshot: () => ({ lines, pictures }),
    },
    {
      ratio: () => Promise.resolve(1.5),
      start(name) {
        let whole = "";
        return {
          put(data) {
            whole += data;
          },
          done: () => `${name}:${whole}`,
          drop: () => dropped.push(name),
        };
      },
    },
    waitFor,
  );
  return {
    store,
    asked,
    dropped,
    says(next: readonly Line[], known: ReadonlyMap<string, string> = pictures) {
      pictures = known;
      lines = next;
      look();
    },
    closes: () => hear({ kind: "closed" }),
    piece(
      path: string,
      at: number,
      size: number,
      data: string | null = ONE,
      modified = 1,
    ) {
      hear({ kind: "piece", path, at, size, modified, data });
    },
  };
}

function open(store: SentStore) {
  return store.subscribe(() => {});
}

test("a picture comes by itself, piece by piece, and a file waits to be asked for", async () => {
  const { store, asked, says, piece } = rig();
  open(store);
  says([line("1", "a.png", "b.pdf")]);
  expect(asked).toEqual(["/1/a.png@0"]);
  expect(store.snapshot().coming.get("/1/a.png")).toBe(0);
  piece("/1/a.png", 0, 6);
  expect(store.snapshot().coming.get("/1/a.png")).toBe(0.5);
  piece("/1/a.png", 3, 6);
  expect(asked).toEqual(["/1/a.png@0", "/1/a.png@3"]);
  await Bun.sleep(0);
  expect(store.snapshot().ratios.get("/1/a.png")).toBe(1.5);
  expect([...store.snapshot().uris]).toEqual([["/1/a.png", "a.png:AAAAAAAA"]]);
  expect(store.snapshot().coming.size).toBe(0);
});

test("the newest pictures come first and ones this phone sent are not asked for", () => {
  const { store, asked, says, piece } = rig();
  open(store);
  says(
    [line("1", "a.png"), line("2", "b.png"), line("3", "c.png")],
    new Map([["/2/b.png", "blob:b"]]),
  );
  piece("/3/c.png", 0, 3);
  expect(asked).toEqual(["/3/c.png@0", "/1/a.png@0"]);
  expect(picturesIn([line("1", "a.png"), line("2", "b.txt")])).toEqual([
    { id: "/1/a.png", name: "a.png" },
  ]);
});

test("a large picture waits until the owner asks for it", () => {
  const { store, asked, says, piece } = rig();
  open(store);
  says([line("1", "a.png")]);
  piece("/1/a.png", 0, UNASKED_MOST + 1);
  expect(store.snapshot().coming.size).toBe(0);
  expect(store.snapshot().uris.size).toBe(0);
  store.take({ id: "/1/a.png", name: "a.png" }, () => {});
  piece("/1/a.png", 0, UNASKED_MOST + 1);
  expect(asked.at(-1)).toBe("/1/a.png@3");
});

test("a file is handed on once it is here, and at once the next time", () => {
  const { store, asked, piece } = rig();
  open(store);
  const got: string[] = [];
  const file = { id: "/1/b.pdf", name: "b.pdf" };
  store.take(file, (uri) => got.push(uri));
  piece("/1/b.pdf", 0, 3);
  store.take(file, (uri) => got.push(uri));
  expect(got).toEqual(["b.pdf:AAAA", "b.pdf:AAAA"]);
  expect(asked).toEqual(["/1/b.pdf@0"]);
});

test("a file that is gone or changes halfway is told so and can be asked for again", () => {
  const { store, asked, dropped, piece } = rig();
  open(store);
  const file = { id: "/1/b.pdf", name: "b.pdf" };
  store.take(file, () => {});
  piece("/1/b.pdf", 0, 0, null);
  expect(store.snapshot().away.has(file.id)).toBe(true);
  store.take(file, () => {});
  expect(store.snapshot().away.has(file.id)).toBe(false);
  piece("/1/b.pdf", 0, 6);
  piece("/1/b.pdf", 3, 6, ONE, 2);
  expect(dropped).toEqual(["b.pdf"]);
  expect(store.snapshot().away.has(file.id)).toBe(true);
  expect(asked).toHaveLength(3);
});

test("an empty file comes whole", () => {
  const { store, piece } = rig();
  open(store);
  const got: string[] = [];
  store.take({ id: "/1/b.txt", name: "b.txt" }, (uri) => got.push(uri));
  piece("/1/b.txt", 0, 0, "");
  expect(got).toEqual(["b.txt:"]);
});

test("a PC that never answers does not hold the next file", async () => {
  const { store, asked, says } = rig(5);
  open(store);
  says([line("1", "a.png", "b.png")]);
  await Bun.sleep(30);
  expect(asked).toEqual(["/1/a.png@0", "/1/b.png@0"]);
  expect(store.snapshot().away.size).toBe(2);
});

test("a closed link starts over once the lines come again", () => {
  const { store, asked, dropped, says, closes, piece } = rig();
  open(store);
  says([line("1", "a.png")]);
  piece("/1/a.png", 0, 6);
  closes();
  expect(dropped).toEqual(["a.png"]);
  expect(store.snapshot().coming.size).toBe(0);
  says([line("1", "a.png")]);
  expect(asked.at(-1)).toBe("/1/a.png@0");
});
