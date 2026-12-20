import type { Locator, Page } from "playwright";
import { JOINER, keptTogether } from "../src/chat/keep";

export const FULL_PULL = 100;

const HOLD_MS = 600;
const STEPS = 12;

async function shown(page: Page, id: string): Promise<Locator[]> {
  const found = await page.getByTestId(id).all();
  const placed = await Promise.all(
    found.map(async (locator) => ({
      locator,
      box: await locator.boundingBox(),
    })),
  );
  return placed
    .flatMap(({ locator, box }) =>
      box === null ? [] : [{ locator, y: box.y }],
    )
    .toSorted((a, b) => a.y - b.y)
    .map((place) => place.locator);
}

export async function read(locator: Locator): Promise<string> {
  return (await locator.innerText()).replaceAll(JOINER, "");
}

export function drawnAs(text: string): string {
  return keptTogether(text);
}

export async function said(page: Page): Promise<string[]> {
  const lines = await shown(page, "said");
  return await Promise.all(lines.map(read));
}

export async function say(page: Page, text: string): Promise<void> {
  const before = await page.getByTestId("line").count();
  await page.getByTestId("composer").fill(text);
  await page.getByTestId("send").click();
  await page
    .getByTestId("line")
    .nth(before + 1)
    .waitFor({ state: "attached" });
}

async function middleOf(page: Page, n: number) {
  const lines = await shown(page, "said");
  const line = lines[n];
  if (line === undefined) {
    throw new Error(`there is no line ${n}`);
  }
  await line.scrollIntoViewIfNeeded();
  const box = await line.boundingBox();
  if (box === null) {
    throw new Error(`line ${n} is not drawn`);
  }
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

export async function swipe(
  page: Page,
  n: number,
  distance = FULL_PULL,
): Promise<void> {
  const { x, y } = await middleOf(page, n);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - distance, y, { steps: STEPS });
  await page.mouse.up();
}

export async function hold(page: Page, n: number): Promise<void> {
  const { x, y } = await middleOf(page, n);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.waitForTimeout(HOLD_MS);
  await page.mouse.up();
}
