import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Page } from "playwright";
import { SAMPLE_COMPUTER, SAMPLE_VERSION } from "../src/link/samplesettings";
import { tokens } from "../src/theme.gen";
import { wordsFor } from "../src/words";
import { drawnAs } from "../tools/touch";
import { build, start, type Web } from "../tools/web";

const SHEET_RISES = 600;
const DRAG_STOPS = 150;
const CAMERA = 62;

let web: Web | null = null;

beforeAll(async () => {
  await build();
  web = await start();
}, 180_000);

afterAll(async () => {
  await web?.close();
});

async function opened(query: string): Promise<Page> {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  return await web.open(`/${query}`, { scheme: "light", scale: 1 });
}

type Place = { readonly name: string; readonly steps: readonly string[] };

const PLACES: readonly Place[] = [
  { name: "settings", steps: ["menu", "place-settings"] },
  { name: "routines", steps: ["menu", "place-routines"] },
  { name: "memory", steps: ["menu", "place-memory"] },
  { name: "skills", steps: ["menu", "place-skills"] },
];

async function went(page: Page, place: Place) {
  for (const step of place.steps) {
    await page.getByTestId(step).click();
  }
}

for (const place of PLACES) {
  test(`the ${place.name} page shows it is waiting while the PC has not answered`, async () => {
    const page = await opened("?quiet=1");
    await went(page, place);
    await page.getByTestId("page-waiting").waitFor();
    expect(await page.getByTestId("page-title").last().textContent()).not.toBe(
      "",
    );
  });

  test(`the ${place.name} page says the PC is not connected once it cannot reach it`, async () => {
    const page = await opened("?away=1");
    await went(page, place);
    await page.getByTestId("page-away").waitFor();
    expect(
      await page
        .getByText(drawnAs(wordsFor("ko").pcAway), { exact: true })
        .count(),
    ).toBe(1);
  });
}

test("a part with nothing in it says so, and an unnamed PC shows the name it goes by", async () => {
  const page = await opened("?bare=1");
  await went(page, {
    name: "vault",
    steps: ["menu", "place-settings", "settings-vault"],
  });
  await page.getByTestId("vault-empty").waitFor();
  await page.getByTestId("back").filter({ visible: true }).click();
  await page.getByTestId("settings-about").click();
  const pc = page.getByTestId("setting-pc");
  await pc.waitFor();
  expect(await pc.inputValue()).toBe("");
  expect(await pc.getAttribute("placeholder")).toBe(SAMPLE_COMPUTER);
});

test("a connectors page left without a connector says so and offers to add one", async () => {
  const page = await opened("?bare=1");
  await page.goto(new URL("/setting?part=connectors&bare=1", page.url()).href);
  await page.getByTestId("connectors-empty").waitFor();
  await page.getByTestId("connectors-empty-add").waitFor();
});

test("the settings are one page of what can be done, each row named, with no PC address", async () => {
  const page = await opened("");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("setting-assistant").waitFor();
  const said = wordsFor("ko");
  for (const label of [
    said.shelfAssistant,
    said.shelfMessengers,
    said.shelfAi,
    said.shelfPc,
    "언어",
    "지침",
    said.partModel,
    said.partConnectors,
    said.partVault,
    said.usage,
    said.partAbout,
  ]) {
    const box = await page.getByText(label, { exact: true }).boundingBox();
    expect(box?.height ?? 0).toBeGreaterThan(0);
  }
  expect(await page.getByText("100.88.12.7", { exact: false }).count()).toBe(0);
});

test("the about page gathers the version, the PC's name and dotori's own links", async () => {
  const page = await opened("");
  await went(page, {
    name: "about",
    steps: ["menu", "place-settings", "settings-about"],
  });
  await page
    .getByTestId("about-version")
    .getByText(SAMPLE_VERSION, { exact: true })
    .waitFor();
  const pc = page.getByTestId("setting-pc");
  await pc.fill("가".repeat(21));
  await pc.press("Enter");
  expect(await pc.inputValue()).toBe("가".repeat(20));
  for (const link of ["setting-update", "setting-source", "setting-issues"]) {
    expect(await page.getByTestId(link).getAttribute("role")).toBe("link");
  }
  await page.getByTestId("setting-license").waitFor();
});

test("a choice sheet holds all its options, and a tap beside it puts it away", async () => {
  const page = await opened("");
  await went(page, {
    name: "language",
    steps: ["menu", "place-settings", "setting-language"],
  });
  const sheet = page.getByTestId("choice-sheet");
  await sheet.waitFor();
  await page.waitForTimeout(SHEET_RISES);
  const around = await sheet.boundingBox();
  const last = await page.getByTestId("choice-en").boundingBox();
  const screen = page.viewportSize();
  expect(around === null || last === null || screen === null).toBe(false);
  expect((last?.y ?? 0) + (last?.height ?? 0)).toBeLessThanOrEqual(
    (around?.y ?? 0) + (around?.height ?? 0),
  );
  expect((around?.y ?? 0) + (around?.height ?? 0)).toBe(screen?.height ?? 0);
  await page.getByTestId("sheet-away").click({ position: { x: 20, y: 20 } });
  await sheet.waitFor({ state: "detached" });
});

async function risen(page: Page) {
  await went(page, {
    name: "language",
    steps: ["menu", "place-settings", "setting-language"],
  });
  const sheet = page.getByTestId("choice-sheet");
  await sheet.waitFor();
  const rising = (await sheet.boundingBox())?.y ?? 0;
  await page.waitForTimeout(SHEET_RISES);
  const up = await sheet.boundingBox();
  const head = await page.getByTestId("sheet-head").boundingBox();
  return {
    sheet,
    rising,
    top: up?.y ?? 0,
    tall: up?.height ?? 0,
    x: (head?.x ?? 0) + (head?.width ?? 0) / 2,
    y: (head?.y ?? 0) + (head?.height ?? 0) / 2,
  };
}

test("a sheet comes up from under the screen, follows a drag on its head, and comes back from a short one", async () => {
  const page = await opened("");
  const { sheet, rising, top, tall, x, y } = await risen(page);
  expect(tall).toBeGreaterThan(0);
  expect(rising).toBeGreaterThan(top);
  expect(top + tall).toBe(page.viewportSize()?.height ?? 0);

  const short = Math.round(tall * 0.25);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x, y + short, { steps: 12 });
  await page.waitForTimeout(DRAG_STOPS);
  const dragged = (await sheet.boundingBox())?.y ?? 0;
  expect(dragged).toBeGreaterThan(top + short / 2);
  expect(dragged).toBeLessThanOrEqual(top + short);
  await page.mouse.up();
  await page.waitForTimeout(SHEET_RISES);
  expect((await sheet.boundingBox())?.y).toBe(top);
});

test("a sheet dragged past halfway goes down and away", async () => {
  const page = await opened("");
  const { sheet, tall, x, y } = await risen(page);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x, y + Math.round(tall * 0.7), { steps: 12 });
  await page.waitForTimeout(DRAG_STOPS);
  await page.mouse.up();
  await sheet.waitFor({ state: "detached" });
});

test("the phone speaks the language dotori's settings keep, and changing it stays on the page", async () => {
  const page = await opened("");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("setting-language").click();
  await page.getByTestId("choice-en").click();
  await page
    .getByTestId("page-title")
    .getByText(wordsFor("en").settings, { exact: true })
    .waitFor();
  expect(await page.getByTestId("settings").count()).toBe(1);
  await page.getByText("Name", { exact: true }).first().waitFor();
});

test("a language the PC changes to while the settings are open redraws them in place", async () => {
  const page = await opened("?later=en");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page
    .getByTestId("page-title")
    .getByText(wordsFor("en").settings, { exact: true })
    .waitFor();
  await page.getByText("이름", { exact: true }).first().waitFor({
    state: "detached",
  });
  await page.getByText("Name", { exact: true }).waitFor();
  expect(await page.getByTestId("settings").count()).toBe(1);
});

async function showing(page: Page, row: string, text: string) {
  await page.getByTestId(row).getByText(text, { exact: true }).waitFor();
}

test("the model page holds what the PC's settings hold, each group under its name", async () => {
  const page = await opened("");
  await went(page, {
    name: "model",
    steps: ["menu", "place-settings", "settings-model"],
  });
  for (const row of [
    "provider",
    "base_url",
    "chat_model",
    "summary_model",
    "api_key",
    "effort",
    "context_window",
    "summary_context_window",
    "max_tokens",
  ]) {
    await page.getByTestId(`setting-${row}`).waitFor();
  }
  for (const group of ["언어 모델", "임베딩 모델"]) {
    await page.getByText(group, { exact: true }).waitFor();
  }
});

test("another provider takes its own model and offers its own effort choices", async () => {
  const page = await opened("");
  await went(page, {
    name: "model",
    steps: ["menu", "place-settings", "settings-model"],
  });
  await page.getByTestId("setting-provider").click();
  await page.getByTestId("choice-openai").click();
  await page.getByTestId("choice-sheet").waitFor({ state: "detached" });
  const chat = page.getByTestId("setting-chat_model");
  await page.getByTestId("choose-chat_model").waitFor();
  expect(await chat.getAttribute("placeholder")).toBe(
    "모델을 선택하거나 입력해 주세요",
  );
  await showing(page, "setting-effort", "서버 기본값");
  await page.getByTestId("setting-effort").click();
  await page.getByTestId("choice-none").click();
  await page.getByTestId("choice-sheet").waitFor({ state: "detached" });
  await showing(page, "setting-effort", "없음");
}, 15_000);

test("a model the server does not list is typed, and one it lists is still picked", async () => {
  const page = await opened("");
  await went(page, {
    name: "model",
    steps: ["menu", "place-settings", "settings-model"],
  });
  await page.getByTestId("setting-provider").click();
  await page.getByTestId("choice-openai_compatible").click();
  await page.getByTestId("choice-sheet").waitFor({ state: "detached" });
  const chat = page.getByTestId("setting-chat_model");
  await chat.fill("my-model");
  await page.getByTestId("choose-chat_model").click();
  await page.getByTestId("choice-sheet").waitFor();
  expect(await chat.inputValue()).toBe("my-model");
  await page.getByTestId("choice-gpt-6.2-mini").click();
  await page.getByTestId("choice-sheet").waitFor({ state: "detached" });
  expect(await chat.inputValue()).toBe("gpt-6.2-mini");
}, 15_000);

test("a row that has run behind the page head still takes a press", async () => {
  const page = await opened("");
  await went(page, { name: "settings", steps: ["menu", "place-settings"] });
  await page.setViewportSize({ width: 390, height: 480 });
  const row = page.getByTestId("settings-instructions");
  await row.waitFor();
  const box = await row.boundingBox();
  const head = await page
    .getByTestId("back")
    .filter({ visible: true })
    .boundingBox();
  if (box === null || head === null) {
    throw new Error("the row and the head were not drawn");
  }
  const middle = head.y + head.height / 2;
  await page.mouse.move(box.x + box.width / 2, box.y);
  await page.mouse.wheel(0, box.y + box.height / 2 - middle);
  await page.waitForFunction(
    ([id, y]) => {
      const drawn = document.querySelector(`[data-testid="${id}"]`);
      const top = drawn?.getBoundingClientRect().top ?? Infinity;
      return top < y;
    },
    ["settings-instructions", middle] as const,
  );
  await page.mouse.click(box.x + box.width / 2, middle);
  await page.getByTestId("setting-page").waitFor();
});

test("a page with a look of its own is never drawn in the device's before the app starts", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open(
    "/",
    { scheme: "light", scale: 1 },
    async (page) => {
      await page.addInitScript(() => {
        localStorage.setItem("dotori.tint", "acorn dark");
        const seen = new MutationObserver(() => {
          if (document.getElementById("root") !== null) {
            seen.disconnect();
            const { backgroundColor, colorScheme } = getComputedStyle(
              document.body,
            );
            Reflect.set(globalThis, "first", [backgroundColor, colorScheme]);
          }
        });
        seen.observe(document, { childList: true, subtree: true });
      });
    },
  );
  const first: unknown = await page.evaluate(() =>
    Reflect.get(globalThis, "first"),
  );
  expect(first).toEqual([
    Bun.color(tokens.colors.acorn.dark.canvas, "rgb"),
    "dark",
  ]);
});

test("a phone laid on its side keeps every page clear of the camera", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/", {
    scheme: "light",
    scale: 1,
    size: { width: 874, height: 402 },
  });
  const devtools = await page.context().newCDPSession(page);
  await devtools.send("Emulation.setSafeAreaInsetsOverride", {
    insets: { left: CAMERA, right: CAMERA },
  });
  for (const [route, edge] of [
    ["/settings", "back-to-chat"],
    ["/memory", "memory-part-recent"],
    ["/browser", "back"],
  ] as const) {
    await page.goto(new URL(route, page.url()).href);
    await page.getByTestId(edge).last().waitFor();
    await expect
      .poll(async () => (await page.getByTestId(edge).last().boundingBox())?.x)
      .toBeGreaterThanOrEqual(CAMERA);
  }
});
