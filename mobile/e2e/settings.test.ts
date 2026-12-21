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

type Place = { readonly name: string; readonly steps: readonly string[] };

const PLACES: readonly Place[] = [
  { name: "settings", steps: ["avatar", "place-settings"] },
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
  const pc = page.getByTestId("setting-pc");
  await pc.waitFor();
  expect(await pc.inputValue()).toBe("");
  expect(await pc.getAttribute("placeholder")).toBe(SAMPLE_COMPUTER);
});

test("the settings are one page of what can be done, each row named, with no PC address", async () => {
  const page = await opened("");
  await page.getByTestId("avatar").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("setting-assistant").waitFor();
  const said = wordsFor("ko");
  for (const label of [
    said.shelfAssistant,
    said.shelfAsk,
    said.shelfMessengers,
    said.shelfPc,
    "언어",
    "지침",
    said.partModel,
    said.partVault,
    said.usage,
  ]) {
    const box = await page.getByText(label, { exact: true }).boundingBox();
    expect(box?.height ?? 0).toBeGreaterThan(0);
  }
  expect(await page.getByText("이름", { exact: true }).count()).toBe(2);
  await page.getByTestId("shelf-pc").getByTestId("setting-pc").waitFor();
  expect(await page.getByText("100.88.12.7", { exact: false }).count()).toBe(0);
});

test("the phone speaks the language dotori's settings keep, and changing it stays on the page", async () => {
  const page = await opened("");
  await page.getByTestId("avatar").click();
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
  await page.getByTestId("avatar").click();
  await page.getByTestId("place-settings").click();
  await page
    .getByTestId("page-title")
    .getByText(wordsFor("en").settings, { exact: true })
    .waitFor();
  await page.getByText("이름", { exact: true }).first().waitFor({
    state: "detached",
  });
  expect(await page.getByText("Name", { exact: true }).count()).toBe(2);
  expect(await page.getByTestId("settings").count()).toBe(1);
});
