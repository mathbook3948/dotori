import { heldShelf, type Shelf } from "../speech/shelving";
import { store } from "../store";
import { tintOf, type Tint } from "./tint";

declare const localStorage:
  | {
      getItem(name: string): string | null;
      setItem(name: string, value: string): void;
    }
  | undefined;

const NAME = "dotori.tint";

function shelfHere(): Shelf {
  if (typeof localStorage === "undefined") {
    return heldShelf();
  }
  const kept = localStorage;
  return {
    read: () => kept.getItem(NAME),
    write: (said) => kept.setItem(NAME, said),
  };
}

export const shelf = shelfHere();

export const worn = store<Tint>(tintOf(shelf.read()));
