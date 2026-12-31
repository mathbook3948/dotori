import { Platform, useWindowDimensions } from "react-native";
import { size } from "./theme";

const GROWS = Platform.OS === "web";

export function useWide(): boolean {
  const { width } = useWindowDimensions();
  return GROWS && width >= size.column;
}
