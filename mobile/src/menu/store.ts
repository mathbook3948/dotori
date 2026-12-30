import { store, type OwnStore, type Store } from "../store";

export type MenuStore = Store<boolean> & {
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
  let shutting: (() => void) | null = null;
  const shown: OwnStore<boolean> = store(initial, () => {
    const heard = back.addEventListener("hardwareBackPress", () => {
      if (!shown.snapshot() || shutting === null) {
        return false;
      }
      shutting();
      set(false);
      return true;
    });
    return () => {
      heard.remove();
      shutting = null;
      shown.change(false);
    };
  });

  function set(next: boolean) {
    if (next !== shown.snapshot()) {
      shown.change(next);
    }
  }

  return {
    subscribe: shown.subscribe,
    snapshot: shown.snapshot,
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
