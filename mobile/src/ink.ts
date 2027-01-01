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

export function raised(): Shade[] {
  const color = `${SHADE}${alpha(0.1)}`;
  return [
    { offsetX: 0, offsetY: 4, blurRadius: 6, spreadDistance: -1, color },
    { offsetX: 0, offsetY: 2, blurRadius: 4, spreadDistance: -2, color },
  ];
}

export type Shade = {
  readonly offsetX: number;
  readonly offsetY: number;
  readonly blurRadius: number;
  readonly spreadDistance?: number;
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
  const [first, second] = [luminance(one), luminance(other)];
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
}

export const OWNER_WORDS = 3.5;

export function lighterInk(palette: Palette): string {
  return luminance(palette.text) > luminance(palette.surface)
    ? palette.text
    : palette.surface;
}

export function onPrimary(
  palette: Palette & { readonly primary: string },
): string {
  const lighter = lighterInk(palette);
  if (contrast(lighter, palette.primary) >= OWNER_WORDS) {
    return lighter;
  }
  return lighter === palette.text ? palette.surface : palette.text;
}

export function inkOn(palette: Palette, fill: string): string {
  return contrast(palette.text, fill) >= contrast(palette.surface, fill)
    ? palette.text
    : palette.surface;
}

const MARK_SHOWS = 1.2;

function mixed(ink: string, fill: string, strength: number): string {
  const channels = [1, 3, 5].map((at) =>
    Math.round(
      Number.parseInt(fill.slice(at, at + 2), 16) * (1 - strength) +
        Number.parseInt(ink.slice(at, at + 2), 16) * strength,
    )
      .toString(16)
      .padStart(2, "0"),
  );
  return ["#", ...channels].join("");
}

export function ownerMark(
  palette: Palette & {
    readonly owner: string;
    readonly "on-owner": string;
    readonly selection: string;
  },
): string {
  const words = palette["on-owner"];
  const strength = Number.parseInt(palette.selection.slice(7), 16) / 255;
  const lift = inkOn(palette, words);
  const shows =
    contrast(mixed(lift, palette.owner, strength), palette.owner) >= MARK_SHOWS;
  return `${shows ? lift : words}${palette.selection.slice(7)}`;
}

const TEXTURE_SHADE = 0.2;

export function shaded(color: string): string {
  const channels = [1, 3, 5].map((at) =>
    Math.round(
      Number.parseInt(color.slice(at, at + 2), 16) * (1 - TEXTURE_SHADE),
    )
      .toString(16)
      .padStart(2, "0"),
  );
  return [color.slice(0, 1), ...channels].join("");
}
