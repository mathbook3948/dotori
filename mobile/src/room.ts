import { Platform, useWindowDimensions } from "react-native";
import type { Edge } from "react-native-safe-area-context";
import { size } from "./theme";

export const SIDES: readonly Edge[] = ["left", "right"];

const GROWS = Platform.OS === "web";

export function useWide(): boolean {
  const { width } = useWindowDimensions();
  return GROWS && width >= size.column;
}
