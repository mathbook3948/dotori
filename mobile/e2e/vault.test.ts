import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Page } from "playwright";
import { build, start, type Web } from "../tools/web";

let web: Web | null = null;

beforeAll(async () => {
  await build();
  web = await start();
}, 180_000);

afterAll(async () => {
  await web?.close();
});

async function openVault(query = ""): Promise<Page> {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open(`/${query}`, { scheme: "light", scale: 1 });
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-vault").click();
  await page.getByTestId("vault").waitFor();
  return page;
}

test("the vault shows caption, site icons, hosts, accounts, and filters by search", async () => {
  const page = await openVault();
  await page.getByTestId("vault-rows").waitFor();
  await page.getByTestId("vault-about").waitFor();
  await page.getByTestId("vault-mark-picture").waitFor();

  const search = page.getByTestId("vault-search");
  await search.fill("github reader");
  expect(
    await page.getByTestId("vault-item-site:https://github.com#b2").count(),
  ).toBe(1);
  expect(await page.getByTestId("vault-item-secret:bank").count()).toBe(0);

  await search.fill("nope-nothing-matches");
  await page.getByTestId("vault-no-match").waitFor();

  await page.getByTestId("vault-search-clear").click();
  expect(await page.getByTestId("vault-item-secret:bank").count()).toBe(1);
});

test("editing a site validates, toggles auto-login, saves, and unlinks via confirm sheet", async () => {
  const page = await openVault();
  await page.getByTestId("vault-item-site:https://github.com#b2").click();
  await page.getByTestId("vault-item-page").waitFor();

  const name = page.getByTestId("vault-site-input");
  await name.fill("   ");
  await page.getByTestId("vault-save").click();
  await page.getByTestId("vault-edit-note").waitFor();

  await name.fill("GitHub Work");
  await page.getByTestId("vault-trusted-switch").click();
  await page.getByTestId("vault-save").click();
  await page.getByTestId("vault-rows").waitFor();
  await page.getByText("GitHub Work", { exact: true }).waitFor();

  await page.getByTestId("vault-item-site:https://github.com#b2").click();
  await page.getByTestId("vault-remove").click();
  await page.getByTestId("vault-remove-ask").waitFor();
  await page.getByTestId("vault-remove-yes").click();
  await page.getByTestId("vault-rows").waitFor();
  expect(
    await page.getByTestId("vault-item-site:https://github.com#b2").count(),
  ).toBe(0);
}, 15_000);

test("editing a token requires re-entering the value when adding a new host and deletes via confirm", async () => {
  const page = await openVault();
  await page.getByTestId("vault-item-secret:bank").click();
  await page.getByTestId("vault-item-page").waitFor();

  const hosts = page.getByTestId("vault-hosts-input");
  await hosts.fill("bank.example.com, pay.example.com");
  await page.getByTestId("vault-save").click();
  await page.getByTestId("vault-edit-note").waitFor();

  await page.getByTestId("vault-value-input").fill("new-token-value");
  await page.getByTestId("vault-save").click();
  await page.getByTestId("vault-rows").waitFor();
  await page
    .getByText("bank.example.com, pay.example.com", { exact: true })
    .waitFor();

  await page.getByTestId("vault-item-secret:bank").click();
  await page.getByTestId("vault-remove").click();
  await page.getByTestId("vault-remove-yes").click();
  await page.getByTestId("vault-rows").waitFor();
  expect(await page.getByTestId("vault-item-secret:bank").count()).toBe(0);
}, 15_000);

test("an account id is added to a kept token without entering the value again", async () => {
  const page = await openVault();
  await page.getByTestId("vault-item-secret:bank").click();
  await page.getByTestId("vault-item-page").waitFor();

  await page.getByTestId("vault-secret-id-input").fill("me@bank.example.com");
  await page.getByTestId("vault-save").click();
  await page.getByTestId("vault-rows").waitFor();
  await page.getByText("me@bank.example.com", { exact: true }).waitFor();
}, 15_000);
