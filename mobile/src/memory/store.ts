import { withoutFact } from "../link/remembered";
import type { FactPage, Link, MemoryList, MemoryPart } from "../link/link";

export type Shown = {
  readonly page: FactPage | null;
  readonly gone: boolean;
};

export type Kept = {
  readonly query: string;
  readonly list: MemoryList | null;
  readonly facts: Readonly<Record<string, Shown>>;
};

export type MemoryStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Kept;
  readonly search: (query: string) => void;
  readonly open: (id: string) => void;
  readonly forget: (id: string) => void;
  readonly split: (page: string, fact: string) => void;
};

export function nothingKept(list: MemoryList): boolean {
  return list.facts.length === 0 && list.query === "";
}

export function partOf(list: MemoryList, id: string): MemoryPart | null {
  return list.parts.find((part) => part.id === id) ?? null;
}

const NOTHING: Kept = { query: "", list: null, facts: {} };

export function memoryStore(link: Link, opened: string | null): MemoryStore {
  const listeners = new Set<() => void>();
  const pending = new Set<string>();
  let kept: Kept =
    opened === null
      ? NOTHING
      : { ...NOTHING, facts: { [opened]: { page: null, gone: false } } };
  let unhear: (() => void) | null = null;

  function change(next: Kept) {
    kept = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function ask() {
    link.memory(kept.query.trim());
    for (const id of Object.keys(kept.facts)) {
      link.fact(id);
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (
            event.kind === "memory" &&
            event.list.query === kept.query.trim()
          ) {
            change({ ...kept, list: event.list });
          } else if (event.kind === "fact" && event.id in kept.facts) {
            change({
              ...kept,
              facts: {
                ...kept.facts,
                [event.id]: { page: event.fact, gone: event.fact === null },
              },
            });
          } else if (event.kind === "again") {
            ask();
          }
        });
        link.memory(kept.query.trim());
        for (const [id, shown] of Object.entries(kept.facts)) {
          if (pending.has(id) || (shown.page === null && !shown.gone)) {
            link.fact(id);
          }
        }
        pending.clear();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => kept,
    search(query) {
      change({ ...kept, query });
      link.memory(query.trim());
    },
    open(id) {
      const shown = kept.facts[id] ?? { page: null, gone: false };
      change({ ...kept, facts: { ...kept.facts, [id]: shown } });
      if (unhear !== null) {
        pending.delete(id);
        link.fact(id);
      } else {
        pending.add(id);
      }
    },
    split(page, fact) {
      const shown = kept.facts[page];
      const opened = shown?.page ?? null;
      if (shown === undefined || opened === null || !link.splitFact(fact)) {
        return;
      }
      const around = opened.around.filter((row) => row.undo?.fact !== fact);
      change({
        ...kept,
        facts: {
          ...kept.facts,
          [page]: { ...shown, page: { ...opened, around } },
        },
      });
    },
    forget(id) {
      if (!link.forgetFact(id)) {
        return;
      }
      pending.delete(id);
      const list = kept.list;
      change({
        ...kept,
        list: list === null ? null : withoutFact(list, id),
        facts: { ...kept.facts, [id]: { page: null, gone: true } },
      });
    },
  };
}
