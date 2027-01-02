import { Platform, useColorScheme } from "react-native";
import { useSyncExternalStore } from "react";
import { FONT } from "./font";
import { once } from "./once";
import { worn } from "./tint/worn";
import { tokens } from "./theme.gen";

export type Scheme = "light" | "dark";

export const palettes = tokens.colors[worn.snapshot().theme];
export const { feature, motion, rounded, size, spacing } = tokens;
export const paints = tokens.colors.character;

export { FONT } from "./font";

export const MONO = Platform.select({
  ios: "Menlo",
  default: "monospace",
});

const written = {
  fontFamily: FONT,
  fontVariant: ["no-common-ligatures"],
} as const;

export const typography = {
  body: { ...tokens.typography.body, ...written },
  display: { ...tokens.typography.display, ...written },
  heading: { ...tokens.typography.heading, ...written },
  title: { ...tokens.typography.title, ...written },
  small: { ...tokens.typography.small, ...written },
  caption: { ...tokens.typography.caption, ...written },
  hint: { ...tokens.typography.hint, ...written },
  code: { ...tokens.typography.code, fontFamily: MONO },
} satisfies Record<keyof typeof tokens.typography, object>;

export function perScheme<T>(
  make: (scheme: Scheme) => T,
): Readonly<Record<Scheme, T>> {
  const light = once(() => make("light"));
  const dark = once(() => make("dark"));
  return {
    get light() {
      return light();
    },
    get dark() {
      return dark();
    },
  };
}

export function useScheme(): Scheme {
  const system = useColorScheme() === "dark" ? "dark" : "light";
  const { look } = useSyncExternalStore(worn.subscribe, worn.snapshot);
  return look === "system" ? system : look;
}

export type Place = {
  readonly flexBasis?: number;
  readonly left?: number;
  readonly top?: number;
  readonly bottom?: number;
  readonly width?: number;
  readonly maxWidth?: number;
  readonly height?: number;
  readonly flexGrow?: number;
  readonly marginTop?: number;
  readonly marginRight?: number;
  readonly paddingTop?: number;
  readonly paddingBottom?: number;
  readonly backgroundColor?: string;
  readonly visibility?: "hidden";
  readonly contentVisibility?: "hidden";
};

export function placed(place: Place): Place {
  return place;
}

export {
  contrast,
  inkOn,
  onPrimary,
  ownerMark,
  raised,
  shaded,
  soft,
} from "./ink";
