export type MenuStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => boolean;
  readonly open: (shut: () => void) => void;
  readonly close: () => void;
};

export type Back = {
  readonly addEventListener: (
    kind: "hardwareBackPress",
    handle: () => boolean,
  ) => { readonly remove: () => void };
};

export function menuStore(back: Back, initial = false): MenuStore {
  const listeners = new Set<() => void>();
  let open = initial;
  let shutting: (() => void) | null = null;
  let heard: { readonly remove: () => void } | null = null;

  function set(next: boolean) {
    if (next === open) {
      return;
    }
    open = next;
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      heard ??= back.addEventListener("hardwareBackPress", () => {
        if (!open || shutting === null) {
          return false;
        }
        shutting();
        set(false);
        return true;
      });
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          heard?.remove();
          heard = null;
          shutting = null;
          open = false;
        }
      };
    },
    snapshot: () => open,
    open(shut) {
      shutting = shut;
      set(true);
    },
    close() {
      shutting = null;
      set(false);
    },
  };
}
