import { store, type Store } from "../store";

export type Query = {
  readonly matches: boolean;
  readonly addEventListener: (kind: "change", then: () => void) => void;
};

export type Looked = {
  readonly visibilityState: string;
  readonly addEventListener: (
    kind: "visibilitychange",
    then: () => void,
  ) => void;
};

export const SURE_MS = 1_000;

export function duskStore(
  query: Query,
  page: Looked,
  sureMs = SURE_MS,
): Store<boolean> {
  const dark = store(query.matches);
  let asking: ReturnType<typeof setTimeout> | null = null;

  function ask() {
    if (asking !== null) {
      clearTimeout(asking);
      asking = null;
    }
    if (
      page.visibilityState !== "hidden" &&
      query.matches !== dark.snapshot()
    ) {
      asking = setTimeout(() => {
        asking = null;
        dark.change(query.matches);
      }, sureMs);
    }
  }

  query.addEventListener("change", ask);
  page.addEventListener("visibilitychange", ask);
  return dark;
}
