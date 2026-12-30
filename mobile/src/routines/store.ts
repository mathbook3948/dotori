import type { Link, RoutineList } from "../link/link";
import { store, type Store } from "../store";

export type RoutinesStore = Store<RoutineList | null> & {
  readonly turn: (id: string, on: boolean) => void;
  readonly remove: (id: string) => void;
};

export function routinesStore(link: Link): RoutinesStore {
  const shown = store<RoutineList | null>(null, () => {
    const unhear = link.open((event) => {
      if (event.kind === "routines") {
        shown.change(event.list);
      } else if (event.kind === "again") {
        link.routines();
      }
    });
    link.routines();
    return unhear;
  });

  return {
    subscribe: shown.subscribe,
    snapshot: shown.snapshot,
    turn(id, on) {
      const list = shown.snapshot();
      if (list === null || !link.turnRoutine(id, on)) {
        return;
      }
      shown.change({
        ...list,
        failed: null,
        routines: list.routines.map((row) =>
          row.id === id ? { ...row, on } : row,
        ),
      });
    },
    remove(id) {
      const list = shown.snapshot();
      if (list === null || !link.removeRoutine(id)) {
        return;
      }
      shown.change({
        ...list,
        failed: null,
        routines: list.routines.filter((row) => row.id !== id),
      });
    },
  };
}
