import { tokens } from "../src/theme.gen";

const { light, dark } = tokens.colors.acorn;

const ground = (look: string, canvas: string) =>
  `html,body{background-color:${canvas};color-scheme:${look}}`;

const STYLE = [
  ground("light", light.canvas),
  `@media (prefers-color-scheme:dark){${ground("dark", dark.canvas)}}`,
  "html,body{overscroll-behavior:none}",
  "@media (pointer:coarse){",
  "body{-webkit-user-select:none;user-select:none;-webkit-touch-callout:none}",
  "input,textarea{-webkit-user-select:text;user-select:text}",
  "}",
].join("");

export const GROUND = [
  `<meta name="theme-color" media="(prefers-color-scheme: light)" content="${light.canvas}">`,
  `<meta name="theme-color" media="(prefers-color-scheme: dark)" content="${dark.canvas}">`,
  `<style>${STYLE}</style>`,
].join("");
