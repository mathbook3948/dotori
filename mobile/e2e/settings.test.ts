import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Page } from "playwright";
import { SAMPLE_COMPUTER } from "../src/link/sample";
import { wordsFor } from "../src/words";
import { drawnAs } from "../tools/touch";
import { build, start, type Web } from "../tools/web";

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

const PARTS = [
  "general",
  "instructions",
  "model",
  "connectors",
  "vault",
  "about",
] as const;

type Place = { readonly name: string; readonly steps: readonly string[] };

const PLACES: readonly Place[] = [
  ...PARTS.map((part) => ({
    name: part,
    steps: ["avatar", "place-settings", `settings-${part}`],
  })),
  { name: "usage", steps: ["avatar", "place-settings", "settings-usage"] },
  { name: "routines", steps: ["avatar", "place-routines"] },
  { name: "memory", steps: ["avatar", "place-memory"] },
  { name: "skills", steps: ["avatar", "place-skills"] },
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
    steps: ["avatar", "place-settings", "settings-vault"],
  });
  await page.getByTestId("setting-empty").waitFor();
  await page.getByTestId("back").filter({ visible: true }).click();
  await page.getByTestId("settings-general").click();
  const pc = page.getByTestId("setting-pc");
  await pc.waitFor();
  expect(await pc.inputValue()).toBe("");
  expect(await pc.getAttribute("placeholder")).toBe(SAMPLE_COMPUTER);
});

test("every settings row shows its name, and the PC the phone is joined to sits in About, not the list", async () => {
  const page = await opened("");
  await page.getByTestId("avatar").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings").waitFor();
  expect(await page.getByTestId("settings-pc").count()).toBe(0);
  await page.getByTestId("settings-general").click();
  for (const label of ["이름", "언어", "이 PC"]) {
    const box = await page.getByText(label, { exact: true }).boundingBox();
    expect(box?.height ?? 0).toBeGreaterThan(0);
  }
  await page.getByTestId("back").filter({ visible: true }).click();
  await page.getByTestId("settings-about").click();
  await page.getByTestId("settings-pc").waitFor();
});

test("the phone speaks the language dotori's settings keep, and changing it stays on the page", async () => {
  const page = await opened("");
  await page.getByTestId("avatar").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-general").click();
  await page.getByTestId("setting-language-en").click();
  await page
    .getByTestId("page-title")
    .getByText(wordsFor("en").partGeneral, { exact: true })
    .waitFor();
  expect(await page.getByTestId("setting-page").count()).toBe(1);
  await page.getByTestId("back").filter({ visible: true }).click();
  await page
    .getByTestId("page-title")
    .getByText(wordsFor("en").settings, { exact: true })
    .waitFor();
});

test("a language the PC changes to while a part is open redraws that part in place", async () => {
  const page = await opened("?later=en");
  await page.getByTestId("avatar").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-general").click();
  await page
    .getByTestId("page-title")
    .getByText(wordsFor("en").partGeneral, { exact: true })
    .waitFor();
  await page.getByText("Name", { exact: true }).waitFor();
  expect(await page.getByText("이름", { exact: true }).count()).toBe(0);
  expect(await page.getByTestId("setting-page").count()).toBe(1);
});
