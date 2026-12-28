export type Change = { readonly onSaved: (() => void) | null };

export type Asks = {
  readonly read: () => void;
  readonly change: (onSaved: (() => void) | null) => void;
  readonly answered: () => Change | null;
  readonly changing: () => boolean;
  readonly leave: () => void;
  readonly clear: () => void;
};

export function asksInOrder(): Asks {
  let waiting: readonly (Change | null)[] = [];
  return {
    read() {
      waiting = [...waiting, null];
    },
    change(onSaved) {
      waiting = [...waiting, { onSaved }];
    },
    answered() {
      const [first = null, ...rest] = waiting;
      waiting = rest;
      return rest.some((ask) => ask !== null) ? null : first;
    },
    changing: () => waiting.some((ask) => ask !== null),
    leave() {
      waiting = waiting.map((ask) => (ask === null ? null : { onSaved: null }));
    },
    clear() {
      waiting = [];
    },
  };
}
