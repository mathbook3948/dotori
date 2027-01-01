import { store, type Store } from "../store";

export type Key = {
  readonly key: string;
  readonly ctrlKey: boolean;
  readonly metaKey: boolean;
  readonly altKey: boolean;
  readonly preventDefault: () => void;
};

export type Keys = {
  addEventListener(
    kind: "keydown",
    then: (key: Key) => void,
    first: boolean,
  ): void;
  removeEventListener(
    kind: "keydown",
    then: (key: Key) => void,
    first: boolean,
  ): void;
};

const COMPOSED = "Process";

export type Deed = "write" | "find";

export function deedOf({ key, ctrlKey, metaKey, altKey }: Key): Deed | null {
  if (altKey) {
    return null;
  }
  if (ctrlKey || metaKey) {
    const letter = key.toLowerCase();
    return letter === "v" ? "write" : letter === "f" ? "find" : null;
  }
  return key === COMPOSED || (key.length === 1 && key !== " ") ? "write" : null;
}

export function typingOn(
  keys: Keys,
  free: Readonly<Record<Deed, () => boolean>>,
  deeds: Readonly<Record<Deed, (key: Key) => void>>,
): Store<null> {
  function pressed(key: Key) {
    const deed = deedOf(key);
    if (deed !== null && free[deed]()) {
      deeds[deed](key);
    }
  }

  return store(null, () => {
    keys.addEventListener("keydown", pressed, true);
    return () => keys.removeEventListener("keydown", pressed, true);
  });
}
