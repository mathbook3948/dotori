import { useSafeAreaInsets } from "react-native-safe-area-context";
import { spacing } from "../theme";
import { HEAD } from "./look";

export function useListEnd(): number {
  return spacing.group + useSafeAreaInsets().bottom;
}

export type HeadRoom = { readonly room: number; readonly lift: number };

export function useHeadRoom(under = true): HeadRoom {
  const room = HEAD + useSafeAreaInsets().top;
  return under ? { room, lift: -room } : { room: 0, lift: 0 };
}
