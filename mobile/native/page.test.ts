import { afterAll, beforeAll, expect, test } from "bun:test";
import { chromium, type Browser, type Page } from "playwright";
import { fileURLToPath } from "node:url";
import { PC } from "../ffi/pc";
import { buildPage } from "../tools/page";
import { drawnAs } from "../tools/touch";
import { PHONE } from "../tools/web";

const WAIT_MS = 10_000;
const page = fileURLToPath(new URL("../dist-page", import.meta.url));

let browser: Browser | null = null;

function textOf(said: unknown, name: string): string {
  const value: unknown =
    typeof said === "object" && said !== null ? Reflect.get(said, name) : null;
  if (typeof value !== "string") {
    throw new Error(`the test PC gave no ${name}`);
  }
  return value;
}

async function besidePc(
  act: (link: string) => Promise<void>,
  knows: readonly string[] = [],
): Promise<void> {
  const pc = Bun.spawn([PC, page, ...knows], { stdin: "pipe", stdout: "pipe" });
  try {
    const { value } = await pc.stdout.getReader().read();
    await act(textOf(JSON.parse(new TextDecoder().decode(value)), "link"));
  } finally {
    pc.kill();
    await pc.exited;
  }
}

async function visitor(): Promise<Page> {
  if (browser === null) {
    throw new Error("the browser did not start");
  }
  const context = await browser.newContext({
    viewport: PHONE,
    locale: "ko-KR",
    hasTouch: true,
    isMobile: true,
  });
  context.setDefaultTimeout(WAIT_MS);
  return await context.newPage();
}

async function says(page: Page, words: string): Promise<void> {
  await page.getByTestId("composer").fill(words);
  await page.getByTestId("send").click();
  await page
    .getByText(drawnAs(`re: ${words}`))
    .first()
    .waitFor();
}

beforeAll(async () => {
  await buildPage(page);
  browser = await chromium.launch();
}, 300_000);

afterAll(async () => {
  await browser?.close();
});

test("a link from the PC opens the chat, which stays open after a reload", async () => {
  await besidePc(async (link) => {
    const page = await visitor();
    const wrong: string[] = [];
    page.on("pageerror", (error) => wrong.push(error.message));
    await page.goto(link);
    await says(page, "안녕");
    expect(new URL(page.url()).hash).toBe("");
    await page.reload();
    await says(page, "다시");
    expect(wrong).toEqual([]);
  });
}, 60_000);

test("the page has dotori's icon and name in a tab and on a home screen", async () => {
  await besidePc(async (link) => {
    const page = await visitor();
    await page.goto(new URL(link).origin);
    const manifest: unknown = await page.evaluate(async () => {
      const said = document.querySelector('link[rel="manifest"]');
      return await (await fetch(said?.getAttribute("href") ?? "")).json();
    });
    expect(manifest).toMatchObject({ name: "dotori", display: "standalone" });
    const drawn = await page.evaluate(async () => {
      const said = await (await fetch("/app.webmanifest")).json();
      const files = [
        ...document.querySelectorAll(
          'link[rel="icon"], link[rel="apple-touch-icon"]',
        ),
      ].map((link) => link.getAttribute("href") ?? "");
      const icons = said.icons.map((icon: { src: string }) => icon.src);
      return await Promise.all(
        [...files, ...icons].map(async (src) => {
          const image = new Image();
          image.src = src;
          await image.decode();
          return image.naturalWidth;
        }),
      );
    });
    expect(drawn).toEqual([256, 180, 192, 192, 512, 512]);
  });
}, 60_000);

test("a visitor without a link meets the greeting, and a used link is refused", async () => {
  await besidePc(async (link) => {
    const stranger = await visitor();
    await stranger.goto(new URL(link).origin);
    await stranger.getByTestId("greeting").waitFor();
    await stranger.getByTestId("start").click();
    expect(await stranger.getByTestId("scan").count()).toBe(0);
    const owner = await visitor();
    await owner.goto(link);
    await owner.getByTestId("composer").waitFor();
    await stranger.getByTestId("code").fill(link);
    await stranger.getByTestId("join").click();
    await stranger.getByTestId("failure").waitFor();
  });
}, 60_000);

test("the owner's browser is linked from the address alone, and stays so", async () => {
  await besidePc(
    async (link) => {
      const page = await visitor();
      const address = new URL(link).origin;
      await page.goto(address);
      await says(page, "주소만");
      await page.goto(address);
      await says(page, "다시 주소만");
    },
    ["owner"],
  );
}, 60_000);

test("two tabs of one browser take turns instead of cutting each other", async () => {
  await besidePc(async (link) => {
    const first = await visitor();
    await first.goto(link);
    await says(first, "첫 탭");
    const second = await first.context().newPage();
    await second.goto(new URL(link).origin);
    await says(second, "둘째 탭");
    await second.waitForTimeout(3_000);
    await says(second, "아직 둘째 탭");
  });
}, 60_000);
