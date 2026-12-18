import { tokens } from "./theme.gen";

type Palette = { readonly text: string; readonly surface: string };

const SHADE = tokens.colors.acorn.light.text;

const NEAR = { light: 0.05, dark: 0.35 } as const;
const FAR = { light: 0.05, dark: 0.25 } as const;

function alpha(strength: number): string {
  return Math.round(strength * 255)
    .toString(16)
    .padStart(2, "0");
}

export type Shade = {
  readonly offsetX: number;
  readonly offsetY: number;
  readonly blurRadius: number;
  readonly color: string;
};

export function soft(look: "light" | "dark", lift: number): Shade[] {
  return [
    {
      offsetX: 0,
      offsetY: 1,
      blurRadius: 2,
      color: `${SHADE}${alpha(NEAR[look])}`,
    },
    {
      offsetX: 0,
      offsetY: 4 * lift,
      blurRadius: 14 * lift,
      color: `${SHADE}${alpha(FAR[look])}`,
    },
  ];
}

function channel(hex: string, at: number): number {
  const value = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
  return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
}

function luminance(hex: string): number {
  return (
    0.2126 * channel(hex, 1) +
    0.7152 * channel(hex, 3) +
    0.0722 * channel(hex, 5)
  );
}

export function contrast(one: string, other: string): number {
  const [light, dark] = [luminance(one), luminance(other)].toSorted(
    (a, b) => b - a,
  );
  return ((light ?? 0) + 0.05) / ((dark ?? 0) + 0.05);
}

export function inkOn(palette: Palette, fill: string): string {
  return contrast(palette.text, fill) >= contrast(palette.surface, fill)
    ? palette.text
    : palette.surface;
}
