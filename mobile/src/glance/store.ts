import type { Glance, Link } from "../link/link";
import { store, type Store } from "../store";

export type GlanceStore = Store<Glance | null> & {
  readonly refresh: () => void;
};

export function glanceStore(link: Link): GlanceStore {
  const seen = store<Glance | null>(null, () => {
    const unhear = link.open((event) => {
      if (event.kind === "glance") {
        seen.change(event.glance);
      } else if (event.kind === "again") {
        link.glance();
      }
    });
    link.glance();
    return unhear;
  });

  return {
    subscribe: seen.subscribe,
    snapshot: seen.snapshot,
    refresh() {
      if (seen.watched()) {
        link.glance();
      }
    },
  };
}
