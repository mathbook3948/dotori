import { useWide } from "../room";
import { firstRows, firstRowsWide } from "./long";

export function useFirstRows() {
  return useWide() ? firstRowsWide : firstRows;
}
