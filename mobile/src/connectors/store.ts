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

type Pending = {
  readonly item: string;
  readonly onSaved: () => void;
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
  let pending: Pending | null = null;
  let unhear: (() => void) | null = null;

  function change(next: Shelf) {
    shelf = next;
    for (const listener of listeners) {
      listener();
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
            const done =
              pending !== null && event.list.note === null
                ? pending.onSaved
                : null;
            pending = null;
            change({ ...shelf, list: event.list, saving: null });
            done?.();
          } else if (event.kind === "siteIcons") {
            change({
              ...shelf,
              icons: mergeIcons(shelf.icons, event.icons),
            });
          } else if (event.kind === "again") {
            pending = null;
            if (shelf.saving !== null) {
              change({ ...shelf, saving: null });
            }
            link.connectors();
          }
        });
        link.connectors();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          pending = null;
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => shelf,
    refresh() {
      if (unhear !== null) {
        link.connectors();
      }
    },
    open(id) {
      pending = null;
      change({
        ...shelf,
        opened: id,
        saving: null,
        list: shelf.list === null ? null : { ...shelf.list, note: null },
      });
    },
    openAdd() {
      pending = null;
      change({
        ...shelf,
        saving: null,
        list: shelf.list === null ? null : { ...shelf.list, note: null },
      });
    },
    cancelPending() {
      pending = null;
      if (shelf.saving !== null) {
        change({ ...shelf, saving: null });
      }
    },
    addMcp(input, onSaved) {
      if (!link.addConnector(input)) {
        return;
      }
      pending = { item: ADD_ITEM, onSaved };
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
      pending = { item: id, onSaved };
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
      pending = null;
      dropItem(id);
    },
    setScriptAsk(id, name, ask) {
      if (!link.setScriptConnectorAsk(name, ask)) {
        return;
      }
      pending = null;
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
      pending = null;
      dropItem(id);
    },
  };
}
