import type { Glance, Link } from "../link/link";

export type Drawer = {
  readonly open: boolean;
  readonly glance: Glance | null;
};

export type DrawerStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Drawer;
  readonly open: () => void;
  readonly close: () => void;
};

export function drawerStore(link: Link): DrawerStore {
  const listeners = new Set<() => void>();
  let drawer: Drawer = { open: false, glance: null };
  let unhear: (() => void) | null = null;

  function change(next: Drawer) {
    drawer = next;
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      unhear ??= link.open((event) => {
        if (event.kind === "glanced") {
          change({ ...drawer, glance: event.glance });
        } else if (event.kind === "again" && drawer.open) {
          link.glance();
        }
      });
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => drawer,
    open() {
      change({ ...drawer, open: true });
      link.glance();
    },
    close() {
      change({ ...drawer, open: false });
    },
  };
}
