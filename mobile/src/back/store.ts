export type Back = {
  readonly addEventListener: (
    kind: "hardwareBackPress",
    handle: () => boolean,
  ) => { readonly remove: () => void };
};

export type Key = {
  readonly key: string;
  readonly repeat: boolean;
  readonly isComposing: boolean;
};

export type Keys = {
  addEventListener(
    kind: "keydown",
    then: (key: Key) => void,
    first: boolean,
  ): void;
};

export function backByEscape(
  keys: Keys,
  busy: () => boolean,
  leave: () => void,
): Back {
  let handles: readonly (() => boolean)[] = [];

  function pressed({ key, repeat, isComposing }: Key) {
    if (key !== "Escape" || repeat || isComposing || busy()) {
      return;
    }
    if (!handles.some((handle) => handle())) {
      leave();
    }
  }

  keys.addEventListener("keydown", pressed, true);

  return {
    addEventListener(_kind, handle) {
      handles = [handle, ...handles];
      return {
        remove() {
          handles = handles.filter((other) => other !== handle);
        },
      };
    },
  };
}
