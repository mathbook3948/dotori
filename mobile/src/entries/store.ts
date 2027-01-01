import { asksInOrder, type Change } from "../link/asks";
import type { Link, LinkEvent, SiteIcon } from "../link/link";
import { store, type Store } from "../store";

type Listed = {
  readonly items: readonly { readonly id: string }[];
  readonly note: { readonly item: string | null } | null;
  readonly late?: boolean;
  readonly login?: {
    readonly fromForm: boolean;
    readonly going: boolean;
  } | null;
};

export type Shelf<L> = {
  readonly list: L | null;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly opened: string | null;
  readonly saving: string | null;
};

export type ShelfStore<L> = Store<Shelf<L>> & {
  readonly refresh: () => void;
  readonly open: (id: string) => void;
  readonly cancelPending: () => void;
};

export type Keeper<L> = {
  readonly shown: ShelfStore<L>;
  readonly leave: () => void;
  readonly saves: (
    went: boolean,
    id: string,
    onSaved: (() => void) | null,
  ) => void;
  readonly drops: (went: boolean, id: string) => void;
};

export function keeper<L extends Listed>(
  link: Link,
  page: "vault" | "connectors",
  listIn: (event: LinkEvent) => L | null,
): Keeper<L> {
  const asks = asksInOrder();
  let held: Change | null = null;
  const shelf = store<Shelf<L>>(
    { list: null, icons: new Map(), opened: null, saving: null },
    () => {
      const unhear = link.open(hear);
      ask();
      return () => {
        asks.clear();
        unhear();
      };
    },
  );

  function change(to: Partial<Shelf<L>>) {
    shelf.change({ ...shelf.snapshot(), ...to });
  }

  function ask() {
    if (link[page]()) {
      asks.read();
    }
  }

  function heardList(list: L) {
    const settled = list.late === true ? null : asks.answered();
    if (settled === null) {
      const note: L["note"] = shelf.snapshot().list?.note ?? null;
      change({ list: { ...list, note } });
      release(list);
      return;
    }
    if (
      settled.onSaved !== null &&
      list.login?.going === true &&
      list.login.fromForm
    ) {
      held ??= settled;
      change({ list });
      return;
    }
    change({ list, saving: null });
    if (list.note === null) {
      settled.onSaved?.();
    }
  }

  function release(list: L) {
    if (held === null || list.login?.going === true) {
      return;
    }
    const { onSaved } = held;
    letGo();
    if ((list.login ?? null) === null) {
      onSaved?.();
    }
  }

  function letGo() {
    held = null;
    settle();
  }

  function hear(event: LinkEvent) {
    const list = listIn(event);
    if (list !== null) {
      heardList(list);
    } else if (event.kind === "unanswered" && event.page.page === page) {
      if (asks.answered() !== null) {
        change({ saving: null });
        ask();
      }
    } else if (event.kind === "siteIcons") {
      const icons = new Map(shelf.snapshot().icons);
      for (const icon of event.icons) {
        icons.set(icon.site, icon);
      }
      change({ icons });
    } else if (event.kind === "again") {
      asks.clear();
      settle();
      ask();
    }
  }

  function settle() {
    if (shelf.snapshot().saving !== null) {
      change({ saving: null });
    }
  }

  function unnoted(): L | null {
    const { list } = shelf.snapshot();
    return list === null ? null : { ...list, note: null };
  }

  return {
    shown: {
      subscribe: shelf.subscribe,
      snapshot: shelf.snapshot,
      refresh() {
        if (shelf.watched()) {
          ask();
        }
      },
      open(id) {
        asks.leave();
        held = null;
        change({ opened: id, saving: null, list: unnoted() });
      },
      cancelPending() {
        asks.leave();
        letGo();
      },
    },
    leave() {
      asks.leave();
      held = null;
      change({ saving: null, list: unnoted() });
    },
    saves(went, id, onSaved) {
      if (went) {
        asks.change(onSaved);
        change({ saving: id, list: unnoted() });
      }
    },
    drops(went, id) {
      if (!went) {
        return;
      }
      asks.change(null);
      const { opened } = shelf.snapshot();
      const list = unnoted();
      change({
        opened: opened === id ? null : opened,
        saving: null,
        list:
          list === null
            ? null
            : { ...list, items: list.items.filter((item) => item.id !== id) },
      });
    },
  };
}
