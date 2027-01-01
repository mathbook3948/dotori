import {
  withoutAlias,
  withoutFact,
  withoutGroupName,
  withoutMember,
} from "../link/remembered";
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
  readonly parts: readonly MemoryPart[];
  readonly facts: Readonly<Record<string, Shown>>;
};

export type MemoryStore = Store<Kept> & {
  readonly search: (query: string) => void;
  readonly open: (id: string) => void;
  readonly forget: (id: string) => void;
  readonly split: (page: string, fact: string) => void;
  readonly splitAlias: (id: string) => void;
  readonly splitGroupName: (id: string) => void;
  readonly leaveGroup: (entity: string, group: string) => void;
};

export function nothingKept(list: MemoryList): boolean {
  return list.facts.length === 0 && list.query === "";
}

export function withParts({ list, parts }: Kept): MemoryList | null {
  return list === null || list.parts.length > 0 ? list : { ...list, parts };
}

export function partOf(list: MemoryList, id: string): MemoryPart | null {
  return list.parts.find((part) => part.id === id) ?? null;
}

const NOTHING: Kept = { query: "", list: null, parts: [], facts: {} };

type Change = (list: MemoryList) => MemoryList;

export function memoryStore(link: Link, opened: string | null): MemoryStore {
  const pending = new Set<string>();
  let asked = 0;
  let late: readonly { readonly to: Change; readonly left: number }[] = [];
  const memory = store<Kept>(
    opened === null
      ? NOTHING
      : { ...NOTHING, facts: { [opened]: { page: null, gone: false } } },
    () => {
      const unhear = link.open(hear);
      const { facts } = memory.snapshot();
      ask();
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

  function ask() {
    if (link.memory(memory.snapshot().query.trim())) {
      asked += 1;
    }
  }

  function arrived(list: MemoryList): MemoryList {
    const changed = late.reduce((was, { to }) => to(was), list);
    asked = Math.max(0, asked - 1);
    late = late
      .map((one) => ({ ...one, left: one.left - 1 }))
      .filter((one) => one.left > 0);
    return changed;
  }

  function changeList(sent: boolean, to: Change) {
    const { list } = memory.snapshot();
    if (!sent) {
      return;
    }
    if (asked > 0) {
      late = [...late, { to, left: asked }];
    }
    if (list !== null) {
      change({ list: to(list) });
    }
  }

  function hear(event: LinkEvent) {
    const { query, facts } = memory.snapshot();
    if (event.kind === "memory") {
      const list = arrived(event.list);
      if (list.query === query.trim()) {
        change({ list, ...(query === "" ? { parts: list.parts } : {}) });
      }
    } else if (event.kind === "fact" && event.id in facts) {
      show(event.id, { page: event.fact, gone: event.fact === null });
    } else if (event.kind === "again") {
      asked = 0;
      late = [];
      ask();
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
      ask();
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
    splitAlias(id) {
      changeList(link.splitAlias(id), (list) => withoutAlias(list, id));
    },
    splitGroupName(id) {
      changeList(link.splitGroupName(id), (list) => withoutGroupName(list, id));
    },
    leaveGroup(entity, group) {
      changeList(link.leaveGroup(entity, group), (list) =>
        withoutMember(list, entity, group),
      );
    },
    forget(id) {
      if (!link.forgetFact(id)) {
        return;
      }
      pending.delete(id);
      changeList(true, (list) => withoutFact(list, id));
      const { facts } = memory.snapshot();
      change({
        facts: { ...facts, [id]: { page: null, gone: true } },
      });
    },
  };
}
