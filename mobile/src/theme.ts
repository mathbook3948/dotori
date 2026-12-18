import { useColorScheme } from "react-native";
import { tokens } from "./theme.gen";

export type Scheme = "light" | "dark";

export const palettes = tokens.colors.acorn;
export const { typography, rounded, spacing } = tokens;

export function useScheme(): Scheme {
  return useColorScheme() === "dark" ? "dark" : "light";
}

export type Place = {
  readonly left?: number;
  readonly top?: number;
  readonly width?: number;
  readonly height?: number;
};

export function placed(place: Place): Place {
  return place;
}

export { contrast, inkOn } from "./ink";
