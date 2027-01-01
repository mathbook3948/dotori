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

export type Grip = "bubble" | "beside";

const BESIDE = 24;

async function boxOf(page: Page, n: number) {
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
  return box;
}

export async function middleOf(page: Page, n: number) {
  const box = await boxOf(page, n);
  const height = page.viewportSize()?.height ?? 0;
  const top = Math.max(0, box.y);
  const bottom = Math.min(height, box.y + box.height);
  return { x: box.x + box.width / 2, y: (top + bottom) / 2 };
}

async function besideOf(page: Page, n: number) {
  const box = await boxOf(page, n);
  const width = page.viewportSize()?.width ?? 0;
  const right = box.x + box.width + BESIDE;
  const x = right + FULL_PULL < width ? right : box.x - BESIDE;
  if (x < 0 || x > width) {
    throw new Error(`line ${n} leaves no room beside it`);
  }
  return { x, y: box.y + box.height / 2 };
}

export async function swipe(
  page: Page,
  n: number,
  distance = FULL_PULL,
  grip: Grip = "bubble",
): Promise<void> {
  const { x, y } =
    grip === "bubble" ? await middleOf(page, n) : await besideOf(page, n);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - distance, y, { steps: STEPS });
  await page.mouse.up();
}

export async function slide(
  page: Page,
  from: { readonly x: number; readonly y: number },
  distance: number,
  stopped = false,
): Promise<void> {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + distance, from.y, { steps: STEPS });
  if (stopped) {
    return;
  }
  await page.mouse.up();
}

export async function holdThenPull(page: Page, n: number): Promise<void> {
  const { x, y } = await middleOf(page, n);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.waitForTimeout(HOLD_MS);
  await page.mouse.move(x - FULL_PULL, y, { steps: STEPS });
  await page.mouse.up();
}

export async function hold(page: Page, n: number): Promise<void> {
  const { x, y } = await middleOf(page, n);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.waitForTimeout(HOLD_MS);
  await page.mouse.up();
}

export async function dragRow(
  page: Page,
  id: string,
  distance: number,
  drop = true,
): Promise<void> {
  const box = await page.getByTestId(id).boundingBox();
  if (box === null) {
    throw new Error(`${id} is not drawn`);
  }
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.waitForTimeout(HOLD_MS);
  await page.mouse.move(x, y + distance, { steps: STEPS });
  if (drop) {
    await page.mouse.up();
  }
}

async function animated(locator: Locator) {
  await locator.evaluate(async (drawn) => {
    for (let at: Element | null = drawn; at !== null; at = at.parentElement) {
      const ending = at
        .getAnimations()
        .filter((each) => each.effect?.getTiming().iterations !== Infinity);
      await Promise.allSettled(ending.map((each) => each.finished));
    }
  });
}

export async function settledBox(locator: Locator) {
  await animated(locator);
  let last = await locator.boundingBox();
  for (let tries = 0; tries < 40; tries += 1) {
    await locator.page().waitForTimeout(50);
    const now = await locator.boundingBox();
    if (now !== null && last !== null && now.x === last.x) {
      return now;
    }
    last = now;
  }
  throw new Error("the element never came to rest");
}

export async function finger(
  page: Page,
  from: { readonly x: number; readonly y: number },
  by: { readonly x?: number; readonly y?: number },
  rests = 0,
): Promise<void> {
  const cdp = await page.context().newCDPSession(page);
  const at = (share: number) => [
    { x: from.x + (by.x ?? 0) * share, y: from.y + (by.y ?? 0) * share },
  ];
  await cdp.send("Input.dispatchTouchEvent", {
    type: "touchStart",
    touchPoints: at(0),
  });
  await page.waitForTimeout(rests);
  for (let step = 1; step <= STEPS; step += 1) {
    await cdp.send("Input.dispatchTouchEvent", {
      type: "touchMove",
      touchPoints: at(step / STEPS),
    });
    await page.waitForTimeout(16);
  }
  await cdp.send("Input.dispatchTouchEvent", {
    type: "touchEnd",
    touchPoints: [],
  });
  await cdp.detach();
}
