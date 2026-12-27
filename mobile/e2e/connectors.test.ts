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

async function openConnectors(query = ""): Promise<Page> {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open(`/${query}`, { scheme: "light", scale: 1 });
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-connectors").click();
  await page.getByTestId("connectors").waitFor();
  return page;
}

test("the connectors list shows MCP, script, broken items, icons, and filters by search", async () => {
  const page = await openConnectors();
  await page.getByTestId("connectors-rows").waitFor();
  await page.getByTestId("connector-mark-picture").waitFor();
  await page.getByTestId("connector-item-mcp:notion").waitFor();
  await page.getByTestId("connector-item-mcp:github").waitFor();
  await page.getByTestId("connector-item-script:ownwork").waitFor();
  await page.getByTestId("connector-item-broken:legacy_sync").waitFor();

  const search = page.getByTestId("connectors-search");
  await search.fill("work 휴가");
  expect(await page.getByTestId("connector-item-script:ownwork").count()).toBe(
    1,
  );
  expect(await page.getByTestId("connector-item-mcp:github").count()).toBe(0);

  await search.fill("nope-nothing-matches");
  await page.getByTestId("connectors-no-match").waitFor();

  await page.getByTestId("connectors-search-clear").click();
  expect(await page.getByTestId("connector-item-mcp:github").count()).toBe(1);
});

test("empty connectors state opens the preset picker with PC-only OAuth presets grouped separately", async () => {
  const page = await openConnectors("?bare=1");
  await page.getByTestId("connectors-empty").waitFor();
  await page.getByTestId("connectors-empty-add").click();
  await page.getByTestId("connector-add-page").waitFor();
  await page.getByTestId("connector-preset-zapier").waitFor();
  await page.getByTestId("connector-add-own").waitFor();
  await page.getByTestId("connector-pc-only-group").waitFor();
  await page.getByTestId("connector-preset-pc-linear").waitFor();
  await page.getByTestId("connector-preset-pc-kakao").waitFor();
});

test("adding a token preset validates required token and adds it to the list", async () => {
  const page = await openConnectors();
  await page.getByTestId("connector-add").click();
  await page.getByTestId("connector-preset-zapier").click();
  await page.getByTestId("connector-form-page").waitFor();
  expect(
    await page.getByTestId("connector-token-page").getAttribute("role"),
  ).toBe("link");

  await page.getByTestId("connector-save").click();
  await page.getByTestId("connector-edit-note").waitFor();

  await page.getByTestId("connector-token-input").fill("zap-secret-token");
  await page.getByTestId("connector-save").click();
  await page.getByTestId("connectors-rows").waitFor();
  await page.getByTestId("connector-item-mcp:zapier").waitFor();
}, 15_000);

test("adding a custom program connector validates program and saves with chosen ask policy", async () => {
  const page = await openConnectors();
  await page.getByTestId("connector-add").click();
  await page.getByTestId("connector-add-own").click();
  await page.getByTestId("connector-form-page").waitFor();

  await page.getByTestId("connector-name-input").fill("local_mcp");
  await page.getByTestId("connector-kind-program").click();
  await page.getByTestId("connector-save").click();
  await page.getByTestId("connector-edit-note").waitFor();

  await page.getByTestId("connector-program-input").fill("npx");
  await page.getByTestId("connector-args-input").fill("-y @example/mcp");
  await page.getByTestId("connector-ask-row").click();
  await page.getByTestId("connector-ask-sheet").waitFor();
  await page.getByTestId("connector-ask-every").click();
  await page.getByTestId("connector-ask-sheet").waitFor({ state: "detached" });

  await page.getByTestId("connector-save").click();
  await page.getByTestId("connectors-rows").waitFor();
  await page.getByTestId("connector-item-mcp:local_mcp").waitFor();
}, 15_000);

test("editing MCP connectors protects active OAuth login, saves changes, and removes via confirm", async () => {
  const page = await openConnectors();
  await page.getByTestId("connector-item-mcp:notion").click();
  await page.getByTestId("connector-item-page").waitFor();
  await page.getByTestId("connector-login-on-pc").waitFor();

  await page
    .getByTestId("connector-address-input")
    .fill("https://other.example.com/mcp");
  await page.getByTestId("connector-save").click();
  await page.getByTestId("connector-edit-note").waitFor();

  await page.getByTestId("back").filter({ visible: true }).click();
  await page.getByTestId("connector-item-mcp:github").click();
  await page.getByTestId("connector-item-page").waitFor();

  await page.getByTestId("connector-name-input").fill("github_work");
  await page.getByTestId("connector-ask-row").click();
  await page.getByTestId("connector-ask-sheet").waitFor();
  await page.getByTestId("connector-ask-every").click();
  await page.getByTestId("connector-ask-sheet").waitFor({ state: "detached" });

  await page.getByTestId("connector-save").click();
  await page.getByTestId("connectors-rows").waitFor();
  await page.getByTestId("connector-item-mcp:github_work").waitFor();

  await page.getByTestId("connector-item-mcp:github_work").click();
  await page.getByTestId("connector-remove").click();
  await page.getByTestId("connector-remove-ask").waitFor();
  await page.getByTestId("connector-remove-yes").click();
  await page.getByTestId("connectors-rows").waitFor();
  expect(await page.getByTestId("connector-item-mcp:github_work").count()).toBe(
    0,
  );
}, 20_000);

test("script connectors change ask policy immediately and both script and broken connectors remove via confirm", async () => {
  const page = await openConnectors();
  await page.getByTestId("connector-item-script:ownwork").click();
  await page.getByTestId("connector-item-page").waitFor();

  await page.getByTestId("connector-ask-row").click();
  await page.getByTestId("connector-ask-sheet").waitFor();
  await page.getByTestId("connector-ask-every").click();
  await page.getByTestId("connector-ask-sheet").waitFor({ state: "detached" });
  await page
    .getByTestId("connector-ask-row")
    .getByText("모든 작업", { exact: true })
    .waitFor();

  await page.getByTestId("connector-remove").click();
  await page.getByTestId("connector-remove-yes").click();
  await page.getByTestId("connectors-rows").waitFor();
  expect(await page.getByTestId("connector-item-script:ownwork").count()).toBe(
    0,
  );

  await page.getByTestId("connector-item-broken:legacy_sync").click();
  await page.getByTestId("connector-broken-status").waitFor();
  await page.getByTestId("connector-remove").click();
  await page.getByTestId("connector-remove-yes").click();
  await page.getByTestId("connectors-rows").waitFor();
  expect(
    await page.getByTestId("connector-item-broken:legacy_sync").count(),
  ).toBe(0);
}, 20_000);
