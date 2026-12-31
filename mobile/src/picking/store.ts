import type { SettingsOption } from "../link/link";
import { store, type Store } from "../store";
import { matching } from "./filter";

export type Field = {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
};

export type Picking = {
  readonly id: string;
  readonly options: readonly SettingsOption[];
  readonly chosen: string;
  readonly field: Field;
  readonly marks?: Readonly<Record<string, string>>;
  readonly query: string;
  readonly at: number;
};

export type Pressed = {
  readonly key: string;
  readonly isComposing: boolean;
  preventDefault(): void;
};

export type Board = {
  addEventListener(
    kind: "keydown",
    then: (pressed: Pressed) => void,
    first: boolean,
  ): void;
};

export type PickingStore = Store<Picking | null> & {
  readonly open: (
    picking: Omit<Picking, "query" | "at">,
    onPick: (id: string) => void,
  ) => void;
  readonly seek: (query: string) => void;
  readonly pick: (id: string) => void;
  readonly shown: () => void;
  readonly close: () => void;
};

export function optionId(id: string, at: number): string {
  return `${id}-option-${String(at)}`;
}

export function pickingStore(
  board: Board,
  reveal: (id: string) => void,
): PickingStore {
  const picking = store<Picking | null>(null);
  let picked: (id: string) => void = () => {};

  function close() {
    picking.change(null);
  }

  function pick(id: string) {
    const then = picked;
    close();
    then(id);
  }

  function shown() {
    const now = picking.snapshot();
    if (now !== null) {
      reveal(optionId(now.id, now.at));
    }
  }

  function step(now: Picking, by: number) {
    const count = matching(now.options, now.query).length;
    if (count > 0) {
      picking.change({ ...now, at: (now.at + by + count) % count });
      shown();
    }
  }

  function heard(pressed: Pressed) {
    const now = picking.snapshot();
    if (now === null || pressed.isComposing) {
      return;
    }
    if (pressed.key === "ArrowDown") {
      pressed.preventDefault();
      step(now, 1);
    } else if (pressed.key === "ArrowUp") {
      pressed.preventDefault();
      step(now, -1);
    } else if (pressed.key === "Enter") {
      pressed.preventDefault();
      const lit = matching(now.options, now.query)[now.at];
      if (lit !== undefined) {
        pick(lit.id);
      }
    }
  }

  board.addEventListener("keydown", heard, true);

  return {
    subscribe: picking.subscribe,
    snapshot: picking.snapshot,
    open(asked, onPick) {
      picked = onPick;
      const at = asked.options.findIndex(({ id }) => id === asked.chosen);
      picking.change({ ...asked, query: "", at: Math.max(0, at) });
    },
    seek(query) {
      const now = picking.snapshot();
      if (now !== null) {
        picking.change({ ...now, query, at: 0 });
      }
    },
    pick,
    shown,
    close,
  };
}
