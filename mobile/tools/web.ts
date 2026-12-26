import { $ } from "bun";
import {
  chromium,
  type Browser,
  type BrowserContext,
  type Page,
} from "playwright";
import { FONT } from "../src/font";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const dist = `${root}dist`;
const fonts = fileURLToPath(
  new URL("../../crates/app/fonts/", import.meta.url),
);

const FACES = [
  { weight: 400, style: "normal", file: "DotoriSans-Regular.ttf" },
  { weight: 700, style: "normal", file: "DotoriSans-Bold.ttf" },
  { weight: 400, style: "italic", file: "DotoriSans-Italic.ttf" },
  { weight: 700, style: "italic", file: "DotoriSans-BoldItalic.ttf" },
]
  .map(
    ({ weight, style, file }) =>
      `@font-face{font-family:"${FONT}";font-weight:${weight};font-style:${style};src:url("/fonts/${file}")}`,
  )
  .join("");

async function page(file: Bun.BunFile): Promise<Response> {
  const html = await file.text();
  return new Response(
    html.replace("</head>", `<style>${FACES}</style></head>`),
    { headers: { "content-type": "text/html" } },
  );
}

export const PHONE = { width: 393, height: 852 } as const;

export const STEP_TIMEOUT_MS = 4_000;

export type Scheme = "light" | "dark";

export async function build(): Promise<void> {
  await $`bunx expo export --platform web --output-dir ${dist}`
    .cwd(root)
    .env({ ...process.env, CI: "1", EXPO_OFFLINE: "1", EXPO_NO_TELEMETRY: "1" })
    .quiet();
}

function serve() {
  return Bun.serve({
    port: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      if (path.startsWith("/fonts/")) {
        return new Response(
          Bun.file(`${fonts}${path.slice("/fonts/".length)}`),
        );
      }
      const file = Bun.file(`${dist}${path}`);
      const html = Bun.file(`${dist}${path.replace(/\/$/, "")}.html`);
      if (path !== "/" && (await file.exists())) {
        return new Response(file);
      }
      if (await html.exists()) {
        return await page(html);
      }
      return await page(Bun.file(`${dist}/index.html`));
    },
  });
}

export type Web = {
  readonly open: (
    route: string,
    look: { readonly scheme: Scheme; readonly scale: number },
    before?: (page: Page) => Promise<void>,
  ) => Promise<Page>;
  readonly close: () => Promise<void>;
};

export async function start(): Promise<Web> {
  const server = serve();
  const browser: Browser = await chromium.launch();
  let showing: BrowserContext | null = null;
  return {
    async open(route, { scheme, scale }, before) {
      await showing?.close();
      const context = await browser.newContext({
        viewport: PHONE,
        deviceScaleFactor: scale,
        colorScheme: scheme,
        locale: "ko-KR",
        hasTouch: true,
        isMobile: true,
      });
      showing = context;
      context.setDefaultTimeout(STEP_TIMEOUT_MS);
      const page = await context.newPage();
      await before?.(page);
      await page.goto(new URL(route, server.url).href);
      await page.getByTestId("screen").last().waitFor();
      return page;
    },
    async close() {
      await browser.close();
      await server.stop(true);
    },
  };
}
