import type { Glance, Link } from "../link/link";

export type GlanceStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Glance;
  readonly look: () => void;
};

const NOTHING: Glance = { coming: [], learned: [], changed: [] };

export function glanceStore(link: Link, looking = false): GlanceStore {
  const listeners = new Set<() => void>();
  let glance: Glance = NOTHING;
  let looked = looking;
  let unhear: (() => void) | null = null;

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (event.kind === "glance") {
            glance = event.glance;
            for (const one of listeners) {
              one();
            }
          } else if (event.kind === "again" && looked) {
            link.glance();
          }
        });
        if (looked) {
          link.glance();
        }
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => glance,
    look() {
      looked = true;
      link.glance();
    },
  };
}
