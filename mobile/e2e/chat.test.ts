import { afterEach, beforeAll, expect, test } from "bun:test";
import { build, open, type App } from "../tools/web";

let app: App | null = null;

beforeAll(build, 120_000);

afterEach(async () => {
  await app?.close();
  app = null;
});

test("a sent line shows at once and the answer follows", async () => {
  app = await open("/", { scheme: "light", scale: 1 });
  const { page } = app;
  await page.getByTestId("composer").fill("안녕");
  await page.getByTestId("send").click();
  await expect(page.getByTestId("composer").inputValue()).resolves.toBe("");
  await page.getByTestId("line").nth(1).waitFor();
  expect(await page.getByTestId("line").allInnerTexts()).toEqual([
    "안녕",
    "안녕?",
  ]);
});

test("enter sends, and blank words are not sent", async () => {
  app = await open("/", { scheme: "dark", scale: 1 });
  const { page } = app;
  const composer = page.getByTestId("composer");
  await composer.fill("   ");
  await composer.press("Enter");
  await composer.fill("hi");
  await composer.press("Enter");
  await page.getByTestId("line").nth(1).waitFor();
  expect(await page.getByTestId("line").allInnerTexts()).toEqual(["hi", "hi?"]);
});
