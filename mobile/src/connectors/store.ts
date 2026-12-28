import { asksInOrder } from "../link/asks";
import type {
  AddConnectorInput,
  ChangeConnectorInput,
  ConnectorList,
  Link,
  SiteIcon,
} from "../link/link";
import { ADD_ITEM } from "./where";

export type Shelf = {
  readonly list: ConnectorList | null;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly opened: string | null;
  readonly saving: string | null;
};

export type ConnectorsStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Shelf;
  readonly refresh: () => void;
  readonly open: (id: string) => void;
  readonly openAdd: () => void;
  readonly cancelPending: () => void;
  readonly addMcp: (input: AddConnectorInput, onSaved: () => void) => void;
  readonly changeMcp: (
    id: string,
    input: ChangeConnectorInput,
    onSaved: () => void,
  ) => void;
  readonly removeMcp: (id: string, name: string) => void;
  readonly setScriptAsk: (id: string, name: string, ask: string) => void;
  readonly removeScript: (id: string, name: string) => void;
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

export function connectorsStore(link: Link): ConnectorsStore {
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
    if (link.connectors()) {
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
          if (event.kind === "connectors") {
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
            event.page.page === "connectors"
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
    openAdd() {
      asks.leave();
      change({
        ...shelf,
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
    addMcp(input, onSaved) {
      if (!link.addConnector(input)) {
        return;
      }
      asks.change(onSaved);
      change({
        ...shelf,
        saving: ADD_ITEM,
        list: shelf.list === null ? null : { ...shelf.list, note: null },
      });
    },
    changeMcp(id, input, onSaved) {
      if (!link.changeConnector(input)) {
        return;
      }
      asks.change(onSaved);
      change({
        ...shelf,
        saving: id,
        list: shelf.list === null ? null : { ...shelf.list, note: null },
      });
    },
    removeMcp(id, name) {
      if (!link.removeConnector(name)) {
        return;
      }
      asks.change(null);
      dropItem(id);
    },
    setScriptAsk(id, name, ask) {
      if (!link.setScriptConnectorAsk(name, ask)) {
        return;
      }
      asks.change(null);
      change({
        ...shelf,
        saving: id,
        list: shelf.list === null ? null : { ...shelf.list, note: null },
      });
    },
    removeScript(id, name) {
      if (!link.removeScriptConnector(name)) {
        return;
      }
      asks.change(null);
      dropItem(id);
    },
  };
}
