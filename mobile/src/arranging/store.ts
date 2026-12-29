import { movedTo } from "./order";

export type Arranging<T> = {
  readonly items: readonly T[];
  readonly id: string;
  readonly places: number;
  readonly landing: boolean;
};

export type ArrangingStore<T> = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Arranging<T> | null;
  readonly lift: (items: readonly T[], id: string) => boolean;
  readonly move: (places: number) => boolean;
  readonly land: (landMs: number, kept: boolean) => void;
};

export function shiftOf<T extends { readonly id: string }>(
  arranging: Arranging<T>,
  id: string,
): number {
  const before = arranging.items.map((item) => item.id);
  const after = movedTo(before, arranging.id, arranging.places);
  return after.indexOf(id) - before.indexOf(id);
}

export function arrangingStore<T extends { readonly id: string }>(
  keep: (ids: readonly string[]) => void,
): ArrangingStore<T> {
  const listeners = new Set<() => void>();
  let now: Arranging<T> | null = null;
  let landed: ReturnType<typeof setTimeout> | null = null;

  function set(next: Arranging<T> | null) {
    now = next;
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          if (landed !== null) {
            clearTimeout(landed);
            landed = null;
          }
          now = null;
        }
      };
    },
    snapshot: () => now,
    lift(items, id) {
      if (now !== null || !items.some((item) => item.id === id)) {
        return false;
      }
      set({ items, id, places: 0, landing: false });
      return true;
    },
    move(places) {
      if (now === null || now.landing) {
        return false;
      }
      const from = now.items.findIndex((item) => item.id === now?.id);
      const held = Math.min(
        now.items.length - 1 - from,
        Math.max(-from, places),
      );
      if (held === now.places) {
        return false;
      }
      set({ ...now, places: held });
      return true;
    },
    land(landMs, kept) {
      if (now === null || now.landing) {
        return;
      }
      const landing = { ...now, places: kept ? now.places : 0, landing: true };
      set(landing);
      landed = setTimeout(() => {
        landed = null;
        if (landing.places !== 0) {
          const ids = landing.items.map((item) => item.id);
          keep(movedTo(ids, landing.id, landing.places));
        }
        set(null);
      }, landMs);
    },
  };
}
