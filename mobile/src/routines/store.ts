import type { Link, RoutineList } from "../link/link";

export type RoutinesStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => RoutineList | null;
  readonly turn: (id: string, on: boolean) => void;
  readonly remove: (id: string) => void;
};

export function routinesStore(link: Link): RoutinesStore {
  const listeners = new Set<() => void>();
  let list: RoutineList | null = null;
  let unhear: (() => void) | null = null;

  function change(next: RoutineList) {
    list = next;
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (event.kind === "routines") {
            change(event.list);
          } else if (event.kind === "again") {
            link.routines();
          }
        });
        link.routines();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => list,
    turn(id, on) {
      if (list === null || !link.turnRoutine(id, on)) {
        return;
      }
      change({
        ...list,
        failed: null,
        routines: list.routines.map((row) =>
          row.id === id ? { ...row, on } : row,
        ),
      });
    },
    remove(id) {
      if (list === null || !link.removeRoutine(id)) {
        return;
      }
      change({
        ...list,
        failed: null,
        routines: list.routines.filter((row) => row.id !== id),
      });
    },
  };
}
