import { type Asks, asksInOrder } from "../link/asks";
import type {
  Link,
  SettingsPage,
  SettingsPart,
  SettingsValue,
} from "../link/link";

function changed(value: SettingsValue, to: string): SettingsValue {
  if (value.kind === "text") {
    return { ...value, text: to };
  }
  if (value.kind === "choice") {
    return { ...value, chosen: to };
  }
  if (value.kind === "secret") {
    return { ...value, set: to !== "" };
  }
  return value;
}

type Change = {
  readonly part: SettingsPart;
  readonly row: string;
  readonly value: string;
  readonly was: string | null;
};

export type Desk = {
  readonly pages: Readonly<Partial<Record<SettingsPart, SettingsPage>>>;
};

export type PartStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => SettingsPage | null;
};

export type SettingsStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Desk;
  readonly open: (part: SettingsPart) => void;
  readonly of: (part: SettingsPart) => PartStore;
  readonly set: (part: SettingsPart, row: string, value: string) => void;
};

export function settingsStore(link: Link): SettingsStore {
  const listeners = new Set<() => void>();
  let desk: Desk = { pages: {} };
  let asked: readonly SettingsPart[] = [];
  let unsent: readonly Change[] = [];
  let unhear: (() => void) | null = null;
  const asks = new Map<SettingsPart, Asks>();
  const parts = new Map<SettingsPart, PartStore>();

  function change(next: Desk) {
    desk = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function kept(page: SettingsPage) {
    change({ pages: { ...desk.pages, [page.part]: page } });
  }

  function asksOf(part: SettingsPart): Asks {
    const known = asks.get(part);
    if (known !== undefined) {
      return known;
    }
    const made = asksInOrder();
    asks.set(part, made);
    return made;
  }

  function heard(page: SettingsPage) {
    const waiting = asksOf(page.part);
    const settled = page.late ? null : waiting.answered();
    const shown = desk.pages[page.part];
    const note = page.note ?? shown?.note ?? null;
    if (shown !== undefined && waiting.changing()) {
      kept({ ...shown, note });
      return;
    }
    kept(page.late || settled !== null ? { ...page, note } : page);
  }

  function ask(part: SettingsPart) {
    if (link.settings(part)) {
      asksOf(part).read();
    }
  }

  function sent({ part, row, value, was }: Change): boolean {
    const went = link.setSetting(part, row, value, was);
    if (went) {
      asksOf(part).change(null);
    }
    return went;
  }

  function subscribe(listener: () => void) {
    listeners.add(listener);
    if (unhear === null) {
      unhear = link.open((event) => {
        if (event.kind === "settings") {
          heard(event.page);
        } else if (
          event.kind === "unanswered" &&
          event.page.page === "settings"
        ) {
          if (asksOf(event.page.part).answered() !== null) {
            ask(event.page.part);
          }
        } else if (event.kind === "again") {
          asks.clear();
          const answering = new Set<SettingsPart>();
          unsent = unsent.filter((change) => {
            if (!sent(change)) {
              return true;
            }
            answering.add(change.part);
            return false;
          });
          for (const part of asked) {
            if (!answering.has(part)) {
              ask(part);
            }
          }
        }
      });
    }
    return () => {
      listeners.delete(listener);
      if (listeners.size === 0) {
        asks.clear();
        unhear?.();
        unhear = null;
      }
    };
  }

  function open(part: SettingsPart) {
    if (!asked.includes(part)) {
      asked = [...asked, part];
    }
    ask(part);
  }

  function partOf(part: SettingsPart): PartStore {
    return {
      subscribe(listener) {
        const stop = subscribe(listener);
        open(part);
        return stop;
      },
      snapshot: () => desk.pages[part] ?? null,
    };
  }

  return {
    of(part) {
      const known = parts.get(part);
      if (known !== undefined) {
        return known;
      }
      const made = partOf(part);
      parts.set(part, made);
      return made;
    },
    subscribe,
    open,
    snapshot: () => desk,
    set(part, row, value) {
      const page = desk.pages[part];
      const before = page?.rows.find((shown) => shown.id === row);
      const was = before?.value.kind === "text" ? before.value.text : null;
      if (page !== undefined) {
        kept({
          ...page,
          note: null,
          rows: page.rows.map((shown) =>
            shown.id === row
              ? { ...shown, value: changed(shown.value, value) }
              : shown,
          ),
        });
      }
      const change = { part, row, value, was };
      if (!sent(change)) {
        unsent = [...unsent, change];
      }
    },
  };
}
