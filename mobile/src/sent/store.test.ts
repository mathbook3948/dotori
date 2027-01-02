import { expect, test } from "bun:test";
import type { Line, LinkEvent } from "../link/link";
import { plainName } from "./name";
import {
  UNASKED_LINES,
  UNASKED_MOST,
  picturesIn,
  sentStore,
  type SentStore,
} from "./store";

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

function rig(waitFor?: number, ratio = () => Promise.resolve(1.5)) {
  const asked: string[] = [];
  const dropped: string[] = [];
  let hear: (event: LinkEvent) => void = () => {};
  let look: () => void = () => {};
  let up = true;
  let lines: readonly Line[] = [];
  let pictures: ReadonlyMap<string, string> = new Map();
  const store = sentStore(
    {
      open(receive) {
        hear = receive;
        return () => {};
      },
      readFile(path, at) {
        if (!up) {
          return false;
        }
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
      ratio,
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
    isDown() {
      up = false;
    },
    closes() {
      up = false;
      hear({ kind: "closed" });
    },
    comesBack() {
      up = true;
      hear({ kind: "again" });
    },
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

test("a picture that came but cannot be drawn is told so", async () => {
  const { store, says, piece } = rig(undefined, () =>
    Promise.reject(new Error("not a picture")),
  );
  open(store);
  says([line("1", "a.png")]);
  piece("/1/a.png", 0, 3);
  await Bun.sleep(0);
  expect(store.snapshot().unreadable.has("/1/a.png")).toBe(true);
  expect(store.snapshot().uris.has("/1/a.png")).toBe(true);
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

test("an old picture comes by itself once its line is in sight, also after the line to the PC dropped", () => {
  const { store, asked, says, closes, comesBack } = rig();
  open(store);
  const old = line("old", "a.png");
  says([
    old,
    ...Array.from({ length: UNASKED_LINES }, (_, n) => line(String(n))),
  ]);
  expect(asked).toEqual([]);
  store.see([old]);
  expect(asked).toEqual(["/old/a.png@0"]);
  closes();
  comesBack();
  expect(asked).toEqual(["/old/a.png@0", "/old/a.png@0"]);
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
  expect(asked.at(-1)).toBe("/1/b.pdf@0");
  expect(store.snapshot().coming.get(file.id)).toBe(0);
  piece("/1/b.pdf", 0, 6, ONE, 2);
  piece("/1/b.pdf", 3, 7, ONE, 2);
  expect(dropped).toEqual(["b.pdf", "b.pdf"]);
  expect(store.snapshot().away.has(file.id)).toBe(true);
  expect(asked).toHaveLength(5);
});

test("a file that changed once halfway comes whole the second time", () => {
  const { store, piece } = rig();
  open(store);
  const got: string[] = [];
  store.take({ id: "/1/b.pdf", name: "b.pdf" }, (uri) => got.push(uri));
  piece("/1/b.pdf", 0, 6);
  piece("/1/b.pdf", 3, 6, ONE, 2);
  piece("/1/b.pdf", 0, 6, "BBBB", 2);
  piece("/1/b.pdf", 3, 6, "CCCC", 2);
  expect(got).toEqual(["b.pdf:BBBBCCCC"]);
});

test("a file the owner asked for still comes after the link was cut", () => {
  const { store, asked, closes, comesBack, says, piece } = rig();
  open(store);
  const got: string[] = [];
  const file = { id: "/1/b.pdf", name: "b.pdf" };
  store.take(file, (uri) => got.push(uri));
  piece(file.id, 0, 6);
  closes();
  says([line("2", "a.png")]);
  expect(store.snapshot().coming.get(file.id)).toBe(0);
  expect(asked).toHaveLength(2);
  comesBack();
  expect(asked.at(-1)).toBe("/1/b.pdf@0");
  piece(file.id, 0, 3);
  expect(got).toEqual(["b.pdf:AAAA"]);
  expect(asked.at(-1)).toBe("/2/a.png@0");
});

test("a picture seen before there is a link comes once there is one", () => {
  const { store, asked, isDown, comesBack, says } = rig();
  isDown();
  open(store);
  says([line("1", "a.png")]);
  expect(asked).toEqual([]);
  expect(store.snapshot().away.size).toBe(0);
  comesBack();
  expect(asked).toEqual(["/1/a.png@0"]);
});

test("a file half here goes on from there when another channel is opened", () => {
  const { store, asked, dropped, comesBack, piece } = rig();
  open(store);
  const got: string[] = [];
  store.take({ id: "/1/b.pdf", name: "b.pdf" }, (uri) => got.push(uri));
  piece("/1/b.pdf", 0, 6);
  comesBack();
  expect(dropped).toEqual([]);
  expect(store.snapshot().coming.get("/1/b.pdf")).toBe(0.5);
  piece("/1/b.pdf", 3, 6, "BBBB");
  expect(asked).toEqual(["/1/b.pdf@0", "/1/b.pdf@3"]);
  expect(got).toEqual(["b.pdf:AAAABBBB"]);
});

test("pictures of the channel left are not fetched ahead of those of the one opened", () => {
  const { store, asked, says, comesBack, piece } = rig();
  open(store);
  says([line("1", "a.png", "b.png")]);
  says([]);
  comesBack();
  says([line("2", "c.png")]);
  piece("/1/a.png", 0, 3);
  piece("/2/c.png", 0, 3);
  expect(asked).toEqual(["/1/a.png@0", "/2/c.png@0"]);
});

test("a name a PC gives stays one plain file name", () => {
  expect(plainName("보고서 1.pdf")).toBe("보고서 1.pdf");
  expect(plainName("..")).toBe("_");
  expect(plainName("../../a.txt")).toBe("__.._a.txt");
  expect(plainName("50%#.png")).toBe("50__.png");
  expect(plainName("")).toBe("_");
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

test("a closed link starts over once it is back", () => {
  const { store, asked, dropped, says, closes, comesBack, piece } = rig();
  open(store);
  says([line("1", "a.png")]);
  piece("/1/a.png", 0, 6);
  closes();
  expect(dropped).toEqual(["a.png"]);
  expect(store.snapshot().coming.size).toBe(0);
  says([line("1", "a.png")]);
  expect(asked).toHaveLength(2);
  comesBack();
  expect(asked.at(-1)).toBe("/1/a.png@0");
  expect(asked).toHaveLength(3);
});
