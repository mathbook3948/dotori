import { useSafeAreaInsets } from "react-native-safe-area-context";
import { spacing } from "../theme";

export function useListEnd(): number {
  return spacing.group + useSafeAreaInsets().bottom;
}
