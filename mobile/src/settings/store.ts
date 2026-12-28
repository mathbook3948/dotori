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

  function heard(page: SettingsPage) {
    const before = desk.pages[page.part]?.note ?? null;
    kept(page.late && page.note === null ? { ...page, note: before } : page);
  }

  function sent({ part, row, value, was }: Change): boolean {
    return link.setSetting(part, row, value, was);
  }

  function subscribe(listener: () => void) {
    listeners.add(listener);
    if (unhear === null) {
      unhear = link.open((event) => {
        if (event.kind === "settings") {
          heard(event.page);
        } else if (event.kind === "again") {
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
              link.settings(part);
            }
          }
        }
      });
    }
    return () => {
      listeners.delete(listener);
      if (listeners.size === 0) {
        unhear?.();
        unhear = null;
      }
    };
  }

  function open(part: SettingsPart) {
    if (!asked.includes(part)) {
      asked = [...asked, part];
    }
    link.settings(part);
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
