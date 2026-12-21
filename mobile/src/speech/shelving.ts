export type Shelf = {
  readonly read: () => string | null;
  readonly write: (code: string) => void;
};

export function heldShelf(first: string | null = null): Shelf {
  let kept = first;
  return {
    read: () => kept,
    write(code) {
      kept = code;
    },
  };
}
