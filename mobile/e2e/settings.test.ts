import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Page } from "playwright";
import { SAMPLE_COMPUTER, SAMPLE_VERSION } from "../src/link/samplesettings";
import { wordsFor } from "../src/words";
import { drawnAs } from "../tools/touch";
import { build, start, type Web } from "../tools/web";

const SHEET_RISES = 600;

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
  await page.getByTestId("setting-empty").waitFor();
  await page.getByTestId("back").filter({ visible: true }).click();
  await page.getByTestId("settings-about").click();
  const pc = page.getByTestId("setting-pc");
  await pc.waitFor();
  expect(await pc.inputValue()).toBe("");
  expect(await pc.getAttribute("placeholder")).toBe(SAMPLE_COMPUTER);
});

test("the settings are one page of what can be done, each row named, with no PC address", async () => {
  const page = await opened("");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("setting-assistant").waitFor();
  const said = wordsFor("ko");
  for (const label of [
    said.shelfAssistant,
    said.shelfAsk,
    said.shelfMessengers,
    said.shelfAi,
    said.shelfPc,
    "언어",
    "지침",
    said.partModel,
    said.partSubSessions,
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
  expect(await page.getByText("Name", { exact: true }).count()).toBe(1);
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
    "chat_by",
    "provider",
    "base_url",
    "chat_model",
    "summary_model",
    "api_key",
    "effort",
    "context_window",
    "max_tokens",
  ]) {
    await page.getByTestId(`setting-${row}`).waitFor();
  }
  for (const group of ["언어 모델", "임베딩 모델", "받아쓰기"]) {
    await page.getByText(group, { exact: true }).waitFor();
  }
});

test("another provider takes its own model, and an effort it lacks goes away", async () => {
  const page = await opened("");
  await went(page, {
    name: "model",
    steps: ["menu", "place-settings", "settings-model"],
  });
  await page.getByTestId("setting-provider").click();
  await page.getByTestId("choice-openai").click();
  await showing(page, "setting-chat_model", "모델을 골라 주세요");
  expect(await page.getByTestId("setting-effort").count()).toBe(0);
});

test("a coding agent for the chat takes the place of the provider", async () => {
  const page = await opened("");
  await went(page, {
    name: "model",
    steps: ["menu", "place-settings", "settings-model"],
  });
  await page.getByTestId("setting-chat_by").click();
  await page.getByTestId("choice-codex").click();
  await page.getByTestId("setting-provider").waitFor({ state: "detached" });
  await page.getByTestId("back").filter({ visible: true }).click();
  await showing(page, "settings-model", "Codex");
});

test("an account of a runner is signed in on the phone", async () => {
  const page = await opened("");
  await went(page, {
    name: "sub-sessions",
    steps: ["menu", "place-settings", "settings-sub_sessions"],
  });
  await page.getByTestId("setting-add_account:r1").click();
  const link = page.getByTestId("setting-page:r1");
  await link.waitFor();
  expect(await link.getAttribute("role")).toBe("link");
  const code = page.getByTestId("setting-code:r1");
  await code.fill("abc-123");
  await code.press("Enter");
  await code.waitFor({ state: "detached" });
});

test("a runner of sub-sessions is removed and another added on the phone", async () => {
  const page = await opened("");
  await went(page, {
    name: "sub-sessions",
    steps: ["menu", "place-settings", "settings-sub_sessions"],
  });
  await page.getByTestId("setting-remove:r1").click();
  await page.getByTestId("setting-name:r1").waitFor({ state: "detached" });
  await page.getByTestId("setting-add").click();
  await page.getByTestId("choice-gemini").click();
  await page.getByText("Gemini CLI", { exact: true }).first().waitFor();
});

test("safe commands run by themselves until the switch is turned off", async () => {
  const page = await opened("");
  await went(page, {
    name: "settings",
    steps: ["menu", "place-settings"],
  });
  const alone = page.getByTestId("setting-commands_alone");
  await alone.waitFor();
  expect(await alone.getAttribute("aria-checked")).toBe("true");
  await alone.click();
  expect(await alone.getAttribute("aria-checked")).toBe("false");
});
