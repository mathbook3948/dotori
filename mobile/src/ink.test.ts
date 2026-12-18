import { expect, test } from "bun:test";
import { contrast, inkOn } from "./ink";
import { tokens } from "./theme.gen";

const palettes = tokens.colors.acorn;

test("contrast is 1 for one color and the same either way round", () => {
  const { text, surface } = palettes.light;
  expect(contrast(text, text)).toBe(1);
  expect(contrast(text, surface)).toBe(contrast(surface, text));
  expect(contrast(text, surface)).toBeGreaterThan(15);
});

test("words on the owner's message stand far enough from primary in both looks", () => {
  for (const palette of [palettes.light, palettes.dark]) {
    const ink = inkOn(palette, palette.primary);
    expect(ink === palette.text || ink === palette.surface).toBe(true);
    expect(contrast(ink, palette.primary)).toBeGreaterThanOrEqual(4.5);
  }
});
