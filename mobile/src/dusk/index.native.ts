import { useColorScheme } from "react-native";

export function useDusk(): boolean {
  return useColorScheme() === "dark";
}
