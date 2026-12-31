import type { Drawer } from "./shelf";
import type { Vault } from "./vault";

export type Kept = {
  readonly length: number;
  readonly key: (at: number) => string | null;
  readonly getItem: (name: string) => string | null;
  readonly setItem: (name: string, value: string) => void;
  readonly removeItem: (name: string) => void;
};

const VAULT = "vault:";
const DRAWER = "drawer:";

export function storedVault(kept: Kept): Vault {
  return {
    read: async (name) => kept.getItem(`${VAULT}${name}`),
    async write(name, value) {
      kept.setItem(`${VAULT}${name}`, value);
    },
    async forget(name) {
      kept.removeItem(`${VAULT}${name}`);
    },
  };
}

export function storedDrawer(kept: Kept): Drawer {
  return {
    names: () =>
      Array.from({ length: kept.length }, (_, at) => kept.key(at))
        .filter((key) => key !== null)
        .filter((key) => key.startsWith(DRAWER))
        .map((key) => key.slice(DRAWER.length)),
    read: (name) => kept.getItem(`${DRAWER}${name}`),
    write(name, words) {
      try {
        kept.setItem(`${DRAWER}${name}`, words);
      } catch {
        kept.removeItem(`${DRAWER}${name}`);
      }
    },
    forget: (name) => kept.removeItem(`${DRAWER}${name}`),
  };
}
