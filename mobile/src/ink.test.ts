import { expect, test } from "bun:test";
import {
  contrast,
  lighterInk,
  OWNER_WORDS,
  onPrimary,
  shaded,
  soft,
} from "./ink";
import { tokens } from "./theme.gen";

const palettes = tokens.colors.acorn;

test("contrast is 1 for one color and the same either way round", () => {
  const { text, surface } = palettes.light;
  expect(contrast(text, text)).toBe(1);
  expect(contrast(text, surface)).toBe(contrast(surface, text));
  expect(contrast(text, surface)).toBeGreaterThan(15);
});

test("words on the owner's message stand far enough from primary in both looks", () => {
  const { acorn, graphite, paper, forest, indigo } = tokens.colors;
  for (const palette of [acorn, graphite, paper, forest, indigo].flatMap(
    (theme) => [theme.light, theme.dark],
  )) {
    const ink = onPrimary(palette);
    expect(ink === palette.text || ink === palette.surface).toBe(true);
    expect(contrast(ink, palette.primary)).toBeGreaterThanOrEqual(OWNER_WORDS);
  }
});

test("words on the owner's message are white in a dark look outside the paper theme", () => {
  const { acorn, graphite, forest, indigo } = tokens.colors;
  for (const { dark } of [acorn, graphite, forest, indigo]) {
    expect(onPrimary(dark)).toBe(lighterInk(dark));
  }
});

test("words on the owner's message are the further ink in a light look", () => {
  const { acorn, graphite, paper, forest, indigo } = tokens.colors;
  for (const { light } of [acorn, graphite, paper, forest, indigo]) {
    const words = contrast(onPrimary(light), light.primary);
    for (const ink of [light.text, light.surface]) {
      expect(words).toBeGreaterThanOrEqual(contrast(ink, light.primary));
    }
  }
  expect(onPrimary(acorn.light)).toBe(acorn.light.text);
});

test("a shadow is two soft layers of one warm shade, stronger in the dark", () => {
  const [lightNear] = soft("light", 1);
  const [darkNear, darkFar] = soft("dark", 2);
  expect(lightNear?.color.slice(0, 7)).toBe(darkNear?.color.slice(0, 7));
  expect(darkNear?.color.slice(7)).toBe("59");
  expect(darkFar?.offsetY).toBe(8);
});

function channels(color: string): number[] {
  return [1, 3, 5].map((at) => Number.parseInt(color.slice(at, at + 2), 16));
}

test("a pattern is the body's paint a fifth of the way toward black", () => {
  for (const paint of Object.values(tokens.colors.character.light)) {
    expect(channels(shaded(paint))).toEqual(
      channels(paint).map((channel) => Math.round(channel * 0.8)),
    );
    expect(shaded(paint)).toHaveLength(paint.length);
  }
});
