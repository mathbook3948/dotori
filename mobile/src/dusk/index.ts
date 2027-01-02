import { useSyncExternalStore } from "react";
import { dusk } from "./here";

export function useDusk(): boolean {
  return useSyncExternalStore(dusk.subscribe, dusk.snapshot);
}
