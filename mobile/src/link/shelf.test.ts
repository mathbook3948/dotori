import { expect, test } from "bun:test";
import type { LinkEvent } from "./link";
import {
  KEPT_SAID,
  memoryDrawer,
  sealedDrawer,
  shelfOver,
  type Shelf,
} from "./shelf";

function told(shelf: Shelf, topic: string | null, said: readonly string[]) {
  shelf.begin();
  shelf.hear(`topic:${String(topic)}`, { kind: "topic", topic });
  for (const line of said) {
    shelf.hear(line, { kind: "turn" });
  }
  shelf.hear("live", { kind: "live", at: null });
}

function topicList(...ids: readonly string[]): LinkEvent {
  return {
    kind: "topics",
    list: ids.map((id) => ({
      id,
      name: id,
      preview: null,
      lastAt: null,
      unread: false,
      instructions: "",
    })),
    defaultUnread: false,
  };
}

test("a new start recalls the conversation shown last, and each one by its channel", () => {
  const drawer = memoryDrawer();
  const shelf = shelfOver(drawer);
  shelf.hear("topics", topicList("work"));
  told(shelf, null, ["a"]);
  told(shelf, "work", ["w"]);

  const next = shelfOver(drawer);
  expect(next.recall()).toEqual(["topics", "topic:work", "w"]);
  expect(next.recall(null)).toEqual(["topic:null", "a"]);
  expect(next.recall()).toEqual(["topics", "topic:null", "a"]);
  expect(next.recall("never")).toBeNull();
});

test("only the newest words are kept, and what other pages hear is not", () => {
  const shelf = shelfOver(memoryDrawer());
  const said = Array.from({ length: KEPT_SAID + 5 }, (_, n) => String(n));
  told(shelf, null, said);
  shelf.hear("busy", { kind: "working", busy: true });
  shelf.hear("glance", { kind: "screenDown" });
  expect(shelf.recall(null)).toEqual(["topic:null", ...said.slice(5)]);
});

test("a record that broke off half way leaves the last whole one", () => {
  const shelf = shelfOver(memoryDrawer());
  told(shelf, null, ["a", "b"]);
  shelf.begin();
  shelf.hear("c", { kind: "turn" });
  shelf.begin();
  expect(shelf.recall(null)).toEqual(["topic:null", "a", "b"]);
});

test("words that come after are written a little later", async () => {
  const drawer = memoryDrawer();
  const shelf = shelfOver(drawer, 5);
  told(shelf, null, ["a"]);
  shelf.hear("b", { kind: "turn" });
  expect(shelfOver(drawer).recall()).toEqual(["topic:null", "a"]);
  await Bun.sleep(20);
  expect(shelfOver(drawer).recall()).toEqual(["topic:null", "a", "b"]);
});

test("a channel that was removed is forgotten, also when it is the one shown", () => {
  const drawer = memoryDrawer();
  const shelf = shelfOver(drawer);
  told(shelf, "home", ["h"]);
  told(shelf, "work", ["w"]);
  shelf.hear("topics", topicList());
  told(shelf, null, ["a"]);
  expect(shelf.recall("work")).toBeNull();
  expect(shelf.recall("home")).toBeNull();
  expect(shelf.recall()).toEqual(["topics", "topic:null", "a"]);
});

test("files another version wrote are passed over", () => {
  const drawer = memoryDrawer();
  told(shelfOver(drawer), null, ["a"]);
  for (const name of drawer.names()) {
    drawer.write(name, '{"later":true}');
  }
  expect(shelfOver(drawer).recall()).toBeNull();
  for (const name of drawer.names()) {
    drawer.write(name, "[[1,2],null,");
  }
  expect(shelfOver(drawer).recall()).toBeNull();
});

test("a closed shelf leaves nothing, and a line still open on it writes nothing more", () => {
  const drawer = memoryDrawer();
  const shelf = shelfOver(drawer);
  told(shelf, null, ["a"]);
  shelf.close();
  expect(drawer.names()).toEqual([]);
  told(shelf, "work", ["w"]);
  shelf.recall("work");
  expect(drawer.names()).toEqual([]);
});

test("a conversation put in the place of another does not open", () => {
  const files = memoryDrawer();
  const drawer = sealedDrawer(files, {
    seal: (place, words) => `${place}|${words}`,
    open: (place, sealed) =>
      sealed.startsWith(`${place}|`)
        ? sealed.slice(place.length + 1)
        : undefined,
  });
  drawer.write("one", "words");
  expect(drawer.read("one")).toBe("words");
  files.write("two", files.read("one") ?? "");
  expect(drawer.read("two")).toBeNull();
});
