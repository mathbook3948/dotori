import { listens } from "../listens";
import { movedTo } from "./order";
import { store, type Store } from "../store";

export type Arranging<T> = {
  readonly items: readonly T[];
  readonly id: string;
  readonly places: number;
  readonly landing: boolean;
};

export type ArrangingStore<T> = Store<Arranging<T> | null> & {
  readonly lift: (items: readonly T[], id: string) => boolean;
  readonly move: (places: number) => boolean;
  readonly land: (landMs: number, kept: boolean) => void;
  readonly stills: (rows: object | null) => void;
};

type Moved = { readonly preventDefault: () => void };

type Touched = {
  readonly addEventListener: (
    kind: "touchmove",
    then: (event: Moved) => void,
    how: { readonly passive: false },
  ) => void;
};

function isTouched(rows: object): rows is Touched {
  return listens(rows);
}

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
  let landed: ReturnType<typeof setTimeout> | null = null;
  const held = store<Arranging<T> | null>(null, () => () => {
    if (landed !== null) {
      clearTimeout(landed);
      landed = null;
    }
    held.change(null);
  });

  function stayStill(event: Moved) {
    if (held.snapshot() !== null) {
      event.preventDefault();
    }
  }

  return {
    subscribe: held.subscribe,
    snapshot: held.snapshot,
    lift(items, id) {
      if (held.snapshot() !== null || !items.some((item) => item.id === id)) {
        return false;
      }
      held.change({ items, id, places: 0, landing: false });
      return true;
    },
    move(places) {
      const now = held.snapshot();
      if (now === null || now.landing) {
        return false;
      }
      const from = now.items.findIndex((item) => item.id === now.id);
      const to = Math.min(now.items.length - 1 - from, Math.max(-from, places));
      if (to === now.places) {
        return false;
      }
      held.change({ ...now, places: to });
      return true;
    },
    land(landMs, kept) {
      const now = held.snapshot();
      if (now === null || now.landing) {
        return;
      }
      const landing = { ...now, places: kept ? now.places : 0, landing: true };
      held.change(landing);
      landed = setTimeout(() => {
        landed = null;
        if (landing.places !== 0) {
          const ids = landing.items.map((item) => item.id);
          keep(movedTo(ids, landing.id, landing.places));
        }
        held.change(null);
      }, landMs);
    },
    stills(rows) {
      if (rows !== null && isTouched(rows)) {
        rows.addEventListener("touchmove", stayStill, { passive: false });
      }
    },
  };
}
