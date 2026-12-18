import { useColorScheme } from "react-native";
import { tokens } from "./theme.gen";

export type Scheme = "light" | "dark";

export const palettes = tokens.colors.acorn;
export const { typography, rounded, spacing } = tokens;

export function useScheme(): Scheme {
  return useColorScheme() === "dark" ? "dark" : "light";
}
