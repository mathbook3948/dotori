import { withoutFact } from "../link/remembered";
import type {
  FactPage,
  Link,
  LinkEvent,
  MemoryList,
  MemoryPart,
} from "../link/link";
import { store, type Store } from "../store";

export type Shown = {
  readonly page: FactPage | null;
  readonly gone: boolean;
};

export type Kept = {
  readonly query: string;
  readonly list: MemoryList | null;
  readonly facts: Readonly<Record<string, Shown>>;
};

export type MemoryStore = Store<Kept> & {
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
  const pending = new Set<string>();
  const memory = store<Kept>(
    opened === null
      ? NOTHING
      : { ...NOTHING, facts: { [opened]: { page: null, gone: false } } },
    () => {
      const unhear = link.open(hear);
      const { query, facts } = memory.snapshot();
      link.memory(query.trim());
      for (const [id, shown] of Object.entries(facts)) {
        if (pending.has(id) || (shown.page === null && !shown.gone)) {
          link.fact(id);
        }
      }
      pending.clear();
      return unhear;
    },
  );

  function change(to: Partial<Kept>) {
    memory.change({ ...memory.snapshot(), ...to });
  }

  function show(id: string, shown: Shown) {
    change({ facts: { ...memory.snapshot().facts, [id]: shown } });
  }

  function hear(event: LinkEvent) {
    const { query, facts } = memory.snapshot();
    if (event.kind === "memory" && event.list.query === query.trim()) {
      change({ list: event.list });
    } else if (event.kind === "fact" && event.id in facts) {
      show(event.id, { page: event.fact, gone: event.fact === null });
    } else if (event.kind === "again") {
      link.memory(query.trim());
      for (const id of Object.keys(facts)) {
        link.fact(id);
      }
    }
  }

  return {
    subscribe: memory.subscribe,
    snapshot: memory.snapshot,
    search(query) {
      change({ query });
      link.memory(query.trim());
    },
    open(id) {
      show(id, memory.snapshot().facts[id] ?? { page: null, gone: false });
      if (memory.watched()) {
        pending.delete(id);
        link.fact(id);
      } else {
        pending.add(id);
      }
    },
    split(page, fact) {
      const shown = memory.snapshot().facts[page];
      const opened = shown?.page ?? null;
      if (shown === undefined || opened === null || !link.splitFact(fact)) {
        return;
      }
      const around = opened.around.filter((row) => row.undo?.fact !== fact);
      show(page, { ...shown, page: { ...opened, around } });
    },
    forget(id) {
      if (!link.forgetFact(id)) {
        return;
      }
      pending.delete(id);
      const { list, facts } = memory.snapshot();
      change({
        list: list === null ? null : withoutFact(list, id),
        facts: { ...facts, [id]: { page: null, gone: true } },
      });
    },
  };
}
