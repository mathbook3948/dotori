import { fileURLToPath } from "node:url";
import { FONT } from "../src/font";

export const FONTS = fileURLToPath(
  new URL("../../crates/app/fonts/", import.meta.url),
);

export const FACES = [
  { weight: 400, style: "normal", file: "DotoriSans-Regular.ttf" },
  { weight: 700, style: "normal", file: "DotoriSans-Bold.ttf" },
  { weight: 400, style: "italic", file: "DotoriSans-Italic.ttf" },
  { weight: 700, style: "italic", file: "DotoriSans-BoldItalic.ttf" },
].map(({ weight, style, file }) => ({
  file,
  rule: `@font-face{font-family:"${FONT}";font-weight:${weight};font-style:${style};src:url("/fonts/${file}")}`,
}));
