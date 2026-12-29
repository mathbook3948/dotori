import { asksInOrder } from "../link/asks";
import type { Link, SiteIcon, VaultList } from "../link/link";

export type Shelf = {
  readonly list: VaultList | null;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly opened: string | null;
  readonly saving: string | null;
};

export type VaultStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Shelf;
  readonly refresh: () => void;
  readonly open: (id: string) => void;
  readonly cancelPending: () => void;
  readonly changeSecret: (
    id: string,
    name: string,
    hosts: readonly string[],
    value: string,
    onSaved: () => void,
  ) => void;
  readonly forgetSecret: (id: string, name: string) => void;
  readonly changeSite: (
    id: string,
    site: string,
    username: string,
    password: string,
    trusted: boolean,
    onSaved: () => void,
  ) => void;
  readonly unlinkSite: (id: string) => void;
};

function mergeIcons(
  before: ReadonlyMap<string, SiteIcon>,
  incoming: readonly SiteIcon[],
): ReadonlyMap<string, SiteIcon> {
  const merged = new Map(before);
  for (const icon of incoming) {
    merged.set(icon.site, icon);
  }
  return merged;
}

export function vaultStore(link: Link): VaultStore {
  const listeners = new Set<() => void>();
  let shelf: Shelf = {
    list: null,
    icons: new Map(),
    opened: null,
    saving: null,
  };
  const asks = asksInOrder();
  let unhear: (() => void) | null = null;

  function change(next: Shelf) {
    shelf = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function ask() {
    if (link.vault()) {
      asks.read();
    }
  }

  function dropItem(id: string) {
    const list = shelf.list;
    change({
      ...shelf,
      opened: shelf.opened === id ? null : shelf.opened,
      saving: null,
      list:
        list === null
          ? null
          : {
              ...list,
              note: null,
              items: list.items.filter((item) => item.id !== id),
            },
    });
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (event.kind === "vault") {
            const settled = asks.answered();
            if (settled === null) {
              const note = shelf.list?.note ?? null;
              change({ ...shelf, list: { ...event.list, note } });
              return;
            }
            change({ ...shelf, list: event.list, saving: null });
            if (event.list.note === null) {
              settled.onSaved?.();
            }
          } else if (
            event.kind === "unanswered" &&
            event.page.page === "vault"
          ) {
            if (asks.answered() !== null) {
              change({ ...shelf, saving: null });
              ask();
            }
          } else if (event.kind === "siteIcons") {
            change({
              ...shelf,
              icons: mergeIcons(shelf.icons, event.icons),
            });
          } else if (event.kind === "again") {
            asks.clear();
            if (shelf.saving !== null) {
              change({ ...shelf, saving: null });
            }
            ask();
          }
        });
        ask();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          asks.clear();
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => shelf,
    refresh() {
      if (unhear !== null) {
        ask();
      }
    },
    open(id) {
      asks.leave();
      change({
        ...shelf,
        opened: id,
        saving: null,
        list: shelf.list === null ? null : { ...shelf.list, note: null },
      });
    },
    cancelPending() {
      asks.leave();
      if (shelf.saving !== null) {
        change({ ...shelf, saving: null });
      }
    },
    changeSecret(id, name, hosts, value, onSaved) {
      if (!link.changeSecret(name, hosts, value)) {
        return;
      }
      asks.change(onSaved);
      change({
        ...shelf,
        saving: id,
        list: shelf.list === null ? null : { ...shelf.list, note: null },
      });
    },
    forgetSecret(id, name) {
      if (!link.forgetSecret(name)) {
        return;
      }
      asks.change(null);
      dropItem(id);
    },
    changeSite(id, site, username, password, trusted, onSaved) {
      if (!link.changeSite(id, site, username, password, trusted)) {
        return;
      }
      asks.change(onSaved);
      change({
        ...shelf,
        saving: id,
        list: shelf.list === null ? null : { ...shelf.list, note: null },
      });
    },
    unlinkSite(id) {
      if (!link.unlinkSite(id)) {
        return;
      }
      asks.change(null);
      dropItem(id);
    },
  };
}
