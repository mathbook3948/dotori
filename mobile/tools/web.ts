import { $ } from "bun";
import { chromium, type Browser, type Page } from "playwright";

const root = new URL("..", import.meta.url).pathname;
const dist = `${root}dist`;

export const PHONE = { width: 393, height: 852 } as const;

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
      const file = Bun.file(`${dist}${path}`);
      const html = Bun.file(`${dist}${path.replace(/\/$/, "")}.html`);
      if (path !== "/" && (await file.exists())) {
        return new Response(file);
      }
      if (await html.exists()) {
        return new Response(html);
      }
      return new Response(Bun.file(`${dist}/index.html`));
    },
  });
}

export type App = {
  readonly page: Page;
  readonly close: () => Promise<void>;
};

export async function open(
  route: string,
  { scheme, scale }: { readonly scheme: Scheme; readonly scale: number },
): Promise<App> {
  const server = serve();
  const browser: Browser = await chromium.launch();
  const page = await browser.newPage({
    viewport: PHONE,
    deviceScaleFactor: scale,
    colorScheme: scheme,
    locale: "ko-KR",
    hasTouch: true,
    isMobile: true,
  });
  await page.goto(new URL(route, server.url).href);
  await page.getByTestId("composer").waitFor();
  return {
    page,
    async close() {
      await browser.close();
      await server.stop(true);
    },
  };
}
