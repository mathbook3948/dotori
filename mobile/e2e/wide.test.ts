import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Page } from "playwright";
import { build, DESKTOP, PHONE, start, type Web } from "../tools/web";
import { SAMPLE_ASK, SAMPLE_JOB_ASK } from "../src/link/sample";
import { tokens } from "../src/theme.gen";
import { said, say } from "../tools/touch";

const { size } = tokens;

let web: Web | null = null;

async function opened(route: string) {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  return await web.open(route, { scheme: "light", scale: 1, size: DESKTOP });
}

async function boxOf(page: Page, id: string) {
  const box = await page.getByTestId(id).last().boundingBox();
  if (box === null) {
    throw new Error(`${id} is not drawn`);
  }
  return box;
}

async function middle(page: Page, id: string) {
  const { x, width } = await boxOf(page, id);
  return x + width / 2;
}

async function gone(page: Page, id: string) {
  await page.getByTestId(id).last().waitFor({ state: "hidden" });
}

beforeAll(async () => {
  await build();
  web = await start();
}, 180_000);

afterAll(async () => {
  await web?.close();
});

test("a wide window keeps the talk and the composer in one column in the middle", async () => {
  const page = await opened("/");
  await say(page, SAMPLE_ASK);
  const composer = await boxOf(page, "composer-area");
  expect(composer.width).toBe(size.column);
  expect(await middle(page, "composer-area")).toBe(DESKTOP.width / 2);
  for (const line of await page.getByTestId("said").all()) {
    const box = await line.boundingBox();
    expect(box?.x).toBeGreaterThanOrEqual(composer.x);
    expect((box?.x ?? 0) + (box?.width ?? 0)).toBeLessThanOrEqual(
      composer.x + composer.width,
    );
  }
});

test("a wide window greets with the words beside the talk, and connects in a form in the middle", async () => {
  const page = await opened("/?first=1");
  const start = await boxOf(page, "start");
  expect(start.width).toBeLessThan(size.form);
  expect(start.x + start.width).toBeLessThan(DESKTOP.width / 2);
  await page.getByTestId("start").click();
  await page.getByTestId("scan").waitFor();
  const scan = await boxOf(page, "scan");
  expect(scan.width).toBeLessThan(size.form);
  expect(scan.x + scan.width).toBeLessThanOrEqual(
    (DESKTOP.width + size.form) / 2,
  );
});

test("the places open as a drawer, and Escape closes it", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click({ trial: true });
  expect((await boxOf(page, "places")).width).toBe(size.drawer);
  await page.keyboard.press("Escape");
  await gone(page, "places");
});

test("a page opens on a card over the chat, and a press beside it closes it", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("page-title").waitFor();
  expect(await page.getByTestId("composer-area").isVisible()).toBe(true);
  await page.mouse.click(20, DESKTOP.height / 2);
  await gone(page, "page-title");
});

test("a page over another takes its place on the card, and Escape goes back one page at a time", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-usage").click();
  await page.getByTestId("usage").waitFor();
  expect(await page.getByTestId("page-outside").count()).toBe(2);
  expect(
    await page.getByTestId("page-outside").filter({ visible: true }).count(),
  ).toBe(1);
  await page.keyboard.press("Escape");
  await gone(page, "usage");
  expect(await page.getByTestId("settings-usage").isVisible()).toBe(true);
  await page.keyboard.press("Escape");
  await gone(page, "page-title");
});

test("a press beside a page with a form keeps what is being filled in", async () => {
  const page = await opened("/vault");
  await page.getByTestId("vault-item-secret:bank").click();
  await page.getByTestId("vault-value-input").fill("half");
  await page.mouse.click(20, DESKTOP.height / 2);
  expect(await page.getByTestId("vault-value-input").inputValue()).toBe("half");
});

test("Escape keeps the instructions being written, as leaving the field does", async () => {
  const page = await opened("/settings");
  await page.getByTestId("settings-instructions").click();
  const field = page.getByTestId("setting-instructions");
  await field.fill("Answer in short.");
  await page.keyboard.press("Escape");
  await gone(page, "setting-instructions");
  await page.getByTestId("settings-instructions").click();
  expect(await field.inputValue()).toBe("Answer in short.");
});

test("a sheet is a dialog in the middle, and Escape closes it alone", async () => {
  const page = await opened("/");
  await page.getByTestId("composer").fill(SAMPLE_JOB_ASK);
  await page.keyboard.press("Enter");
  await page.getByTestId("job").click();
  await page.getByTestId("job-sheet").waitFor();
  await page.getByTestId("job-close").click({ trial: true });
  const sheet = await boxOf(page, "job-sheet");
  expect(sheet.width).toBeLessThanOrEqual(size.walk);
  expect(await middle(page, "job-sheet")).toBe(DESKTOP.width / 2);
  expect(sheet.y + sheet.height).toBeLessThan(DESKTOP.height);
  await page.keyboard.press("Escape");
  await gone(page, "job-sheet");
  expect(await page.getByTestId("job").isVisible()).toBe(true);
});

test("Enter sends, and Shift and Enter start a new line", async () => {
  const page = await opened("/");
  await page.getByTestId("composer").click();
  await page.keyboard.type("one");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("two");
  expect(await page.getByTestId("composer").inputValue()).toBe("one\ntwo");
  await page.keyboard.press("Enter");
  await page.getByTestId("line").first().waitFor();
  expect((await said(page))[0]).toBe("one\ntwo");
  expect(await page.getByTestId("composer").inputValue()).toBe("");
});

test("a window made narrow while a page is open turns to the phone's layout and keeps the page", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("page-title").waitFor();
  await page.setViewportSize(PHONE);
  await page.getByTestId("page-outside").waitFor({ state: "detached" });
  expect(await page.getByTestId("page-title").isVisible()).toBe(true);
  await page.getByTestId("back").click();
  await gone(page, "page-title");
  expect((await boxOf(page, "composer-area")).width).toBe(PHONE.width);
});
