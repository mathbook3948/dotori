import { expect, test } from "bun:test";
import { storedDrawer, storedVault, type Kept } from "./stored";

function kept(room: number): Kept {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    key: (at) => [...items.keys()][at] ?? null,
    getItem: (name) => items.get(name) ?? null,
    setItem(name, value) {
      if (value.length > room) {
        throw new Error("full");
      }
      items.set(name, value);
    },
    removeItem(name) {
      items.delete(name);
    },
  };
}

test("the drawer lists only its own, and never the keys of the vault", async () => {
  const shared = kept(100);
  const vault = storedVault(shared);
  const drawer = storedDrawer(shared);
  await vault.write("device", "key");
  drawer.write("last", "words");
  expect(drawer.names()).toEqual(["last"]);
  drawer.forget("last");
  expect(drawer.names()).toEqual([]);
  expect(await vault.read("device")).toBe("key");
  await vault.forget("device");
  expect(await vault.read("device")).toBeNull();
});

test("a conversation too long to keep is dropped instead of left old", () => {
  const drawer = storedDrawer(kept(5));
  drawer.write("last", "old");
  drawer.write("last", "much longer");
  expect(drawer.read("last")).toBeNull();
});
