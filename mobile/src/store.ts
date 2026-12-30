export type Store<T> = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => T;
};

export type OwnStore<T> = Store<T> & {
  readonly change: (next: T) => void;
  readonly watched: () => boolean;
};

const nothing = () => {};

export function store<T>(
  first: T,
  start: () => () => void = () => nothing,
): OwnStore<T> {
  const listeners = new Set<() => void>();
  let now = first;
  let stop: (() => void) | null = null;

  return {
    subscribe(listener) {
      listeners.add(listener);
      stop ??= start();
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          stop?.();
          stop = null;
        }
      };
    },
    snapshot: () => now,
    change(next) {
      now = next;
      for (const listener of listeners) {
        listener();
      }
    },
    watched: () => listeners.size > 0,
  };
}
