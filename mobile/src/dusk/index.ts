import { useSyncExternalStore } from "react";
import { duskStore, type Looked, type Query } from "./store";

declare const document: Looked;
declare const matchMedia: (query: string) => Query;

export const dusk = duskStore(
  matchMedia("(prefers-color-scheme: dark)"),
  document,
);

export function useDusk(): boolean {
  return useSyncExternalStore(dusk.subscribe, dusk.snapshot);
}
