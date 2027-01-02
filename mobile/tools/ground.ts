import { fileURLToPath } from "node:url";
import { tokens } from "../src/theme.gen";

const { light, dark } = tokens.colors.acorn;

const UNZOOMED = 16;

const ground = (look: string, canvas: string) =>
  `html,body{background-color:${canvas};color-scheme:${look}}`;

const STYLE = [
  ground("light", light.canvas),
  `@media (prefers-color-scheme:dark){${ground("dark", dark.canvas)}}`,
  "html,body{overscroll-behavior:none}",
  "body *{overflow-wrap:anywhere!important}",
  "@media (pointer:coarse){",
  "body{-webkit-user-select:none;user-select:none;-webkit-touch-callout:none}",
  "input,textarea{-webkit-user-select:text;user-select:text}",
  `input,textarea{font-size:${String(UNZOOMED)}px!important}`,
  "}",
].join("");

const GROUND = [
  `<meta name="theme-color" media="(prefers-color-scheme: light)" content="${light.canvas}">`,
  `<meta name="theme-color" media="(prefers-color-scheme: dark)" content="${dark.canvas}">`,
  `<style>${STYLE}</style>`,
].join("");

const {
  outputs: [painting],
} = await Bun.build({
  entrypoints: [
    fileURLToPath(new URL("../src/tint/first.ts", import.meta.url)),
  ],
  target: "browser",
  format: "iife",
  minify: true,
});
const PAINT = `<script>${(await painting?.text()) ?? ""}</script>`;

const BODY = /<body[^>]*>/;
const VIEWPORT = /(<meta name="viewport" content="[^"]*)"/;

export function grounded(html: string, more: string): string {
  if (!VIEWPORT.test(html)) {
    throw new Error("the web export names no viewport");
  }
  if (!BODY.test(html)) {
    throw new Error("the web export has no body to paint");
  }
  return html
    .replace(VIEWPORT, '$1, viewport-fit=cover"')
    .replace("</head>", `${GROUND}${more}</head>`)
    .replace(BODY, (body) => `${body}${PAINT}`);
}
