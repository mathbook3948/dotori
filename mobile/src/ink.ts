import { tokens } from "./theme.gen";

type Palette =
  typeof tokens.colors.acorn.light | typeof tokens.colors.acorn.dark;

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
