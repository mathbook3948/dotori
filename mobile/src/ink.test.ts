import { expect, test } from "bun:test";
import { contrast, inkOn, soft } from "./ink";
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
    const ink = inkOn(palette, palette.primary);
    expect(ink === palette.text || ink === palette.surface).toBe(true);
    expect(contrast(ink, palette.primary)).toBeGreaterThanOrEqual(4.5);
  }
});

test("a shadow is two soft layers of one warm shade, stronger in the dark", () => {
  const [lightNear] = soft("light", 1);
  const [darkNear, darkFar] = soft("dark", 2);
  expect(lightNear?.color.slice(0, 7)).toBe(darkNear?.color.slice(0, 7));
  expect(darkNear?.color.slice(7)).toBe("59");
  expect(darkFar?.offsetY).toBe(8);
});
