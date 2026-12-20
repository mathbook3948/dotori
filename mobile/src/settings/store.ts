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
  if (value.kind === "toggle") {
    return { ...value, on: to === ON };
  }
  if (value.kind === "secret") {
    return { ...value, set: to !== "" };
  }
  return value;
}

export const ON = "on";
export const OFF = "off";

export type Desk = {
  readonly index: SettingsPage | null;
  readonly part: SettingsPart | null;
  readonly opened: SettingsPage | null;
};

export type SettingsStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Desk;
  readonly open: (part: SettingsPart) => void;
  readonly set: (row: string, value: string) => void;
};

export function settingsStore(link: Link): SettingsStore {
  const listeners = new Set<() => void>();
  let desk: Desk = { index: null, part: null, opened: null };
  let unhear: (() => void) | null = null;

  function change(next: Desk) {
    desk = next;
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (event.kind === "settings" && event.page.part === "index") {
            change({ ...desk, index: event.page });
          } else if (
            event.kind === "settings" &&
            event.page.part === desk.part
          ) {
            change({ ...desk, opened: event.page });
          } else if (event.kind === "again") {
            link.settings("index");
            if (desk.part !== null) {
              link.settings(desk.part);
            }
          }
        });
        link.settings("index");
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => desk,
    open(part) {
      if (part !== desk.part) {
        change({ ...desk, part, opened: null });
      }
      link.settings(part);
    },
    set(row, value) {
      if (desk.part === null) {
        return;
      }
      const before = desk.opened?.rows.find((shown) => shown.id === row);
      const was = before?.value.kind === "text" ? before.value.text : null;
      if (desk.opened !== null) {
        change({
          ...desk,
          opened: {
            ...desk.opened,
            note: null,
            rows: desk.opened.rows.map((shown) =>
              shown.id === row
                ? { ...shown, value: changed(shown.value, value) }
                : shown,
            ),
          },
        });
      }
      link.setSetting(desk.part, row, value, was);
    },
  };
}
