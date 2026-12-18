import { afterAll, beforeAll, expect, test } from "bun:test";
import { build, start, type Web } from "../tools/web";

let web: Web | null = null;

async function opened(scheme: "light" | "dark") {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  return await web.open("/", { scheme, scale: 1 });
}

beforeAll(async () => {
  await build();
  web = await start();
}, 180_000);

afterAll(async () => {
  await web?.close();
});

test("a sent line shows at once and the answer follows", async () => {
  const page = await opened("light");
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
  const page = await opened("dark");
  const composer = page.getByTestId("composer");
  await composer.fill("   ");
  await composer.press("Enter");
  await composer.fill("hi");
  await composer.press("Enter");
  await page.getByTestId("line").nth(1).waitFor();
  expect(await page.getByTestId("line").allInnerTexts()).toEqual(["hi", "hi?"]);
});
