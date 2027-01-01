import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Page } from "playwright";
import { build, DESKTOP, PHONE, start, type Web } from "../tools/web";
import {
  SAMPLE_ASK,
  SAMPLE_FAILURE_ASK,
  SAMPLE_FORM,
  SAMPLE_FORM_ASK,
  SAMPLE_JOB_ASK,
  SAMPLE_LONG_ASK,
  SAMPLE_ROUTINES,
} from "../src/link/sample";
import { tokens } from "../src/theme.gen";
import { read, said, say, settledBox } from "../tools/touch";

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

test("the talk starts under the head and grows down, as in the PC's window", async () => {
  const page = await opened("/");
  await say(page, "hi");
  const head = await boxOf(page, "head");
  const line = await page.getByTestId("said").first().boundingBox();
  expect(line?.y).toBeGreaterThan(head.y + head.height);
  expect(line?.y).toBeLessThan(DESKTOP.height / 2);
});

test("a line shows its time and a copy button only while the mouse is on it", async () => {
  const page = await opened("/");
  await say(page, "hi");
  expect(await page.getByTestId("line-meta").count()).toBe(0);
  const line = page.getByTestId("line").first();
  await line.hover();
  await page.getByTestId("line-copy").click({ trial: true });
  const { y, height } = await boxOf(page, "line-meta");
  const under = await line.boundingBox();
  expect(y + height).toBeLessThanOrEqual(
    (under?.y ?? 0) + (under?.height ?? 0),
  );
  await page.getByTestId("composer").hover();
  await gone(page, "line-meta");
});

test("a right click opens the line's menu at the pointer, and replying goes on in the composer", async () => {
  const page = await opened("/");
  await say(page, "hi");
  const box = await page.getByTestId("said").first().boundingBox();
  const at = {
    x: Math.round((box?.x ?? 0) + 6),
    y: Math.round((box?.y ?? 0) + 6),
  };
  await page.mouse.click(at.x, at.y, { button: "right" });
  const menu = await settledBox(page.getByTestId("held-menu"));
  expect(menu.x).toBeCloseTo(at.x, 0);
  expect(menu.y).toBeCloseTo(at.y, 0);
  await page.getByTestId("menu-reply").click();
  await page.getByTestId("replying").waitFor();
  await page.keyboard.type("yes");
  expect(await page.getByTestId("composer").inputValue()).toBe("yes");
});

function carrying(name: string, text: boolean): string {
  return `(() => {
    const held = new DataTransfer();
    held.items.add(new File(["words"], ${JSON.stringify(name)}));
    if (${String(text)}) held.setData("text/plain", "words");
    return held;
  })()`;
}

test("a file dropped on the talk and a picture pasted into it wait to be sent", async () => {
  const page = await opened("/");
  const dropped = {
    dataTransfer: await page.evaluateHandle(carrying("plan.pdf", false)),
  };
  await page.getByTestId("head").dispatchEvent("dragenter", dropped);
  await page.getByTestId("drop-room").dispatchEvent("dragleave", dropped);
  await gone(page, "drop-room");
  await page.getByTestId("head").dispatchEvent("dragenter", dropped);
  await page.getByTestId("drop-room").dispatchEvent("drop", dropped);
  await gone(page, "drop-room");
  await page.getByTestId("draft").waitFor();
  const paste = (name: string, text: boolean) =>
    page.evaluate(
      `document.querySelector('[data-testid="composer"]').dispatchEvent(new ClipboardEvent("paste", { clipboardData: ${carrying(name, text)}, bubbles: true, cancelable: true }))`,
    );
  expect(await paste("words.png", true)).toBe(true);
  expect(await paste("shot.png", false)).toBe(false);
  await page.getByTestId("draft-picture").waitFor();
  expect(await page.getByTestId("draft").count()).toBe(2);
});

test("letters typed with nothing else taking them go to the composer", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("places").waitFor();
  await page.keyboard.press("Escape");
  await gone(page, "places");
  await page.keyboard.type("a");
  await page.getByTestId("menu").focus();
  await page.keyboard.type("bc");
  expect(await page.getByTestId("composer").inputValue()).toBe("abc");
  await page.keyboard.press("Control+f");
  await page.getByTestId("find-input").waitFor();
});

test("words of a line can be selected with the mouse", async () => {
  const page = await opened("/");
  await say(page, "hello there");
  const box = await page.getByTestId("said").first().boundingBox();
  if (box === null) {
    throw new Error("the line is not drawn");
  }
  const y = box.y + box.height / 2;
  await page.mouse.move(box.x + 1, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width - 1, y, { steps: 8 });
  await page.mouse.up();
  expect(
    await page.evaluate("getSelection().toString().length"),
  ).toBeGreaterThan(5);
  expect(await page.getByTestId("places").count()).toBe(0);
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

test("the drawer lists what comes next and what is new, and a row opens its own page", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  for (const part of ["routines", "memory", "skills"]) {
    await page.getByTestId(`shelf-${part}`).waitFor();
  }
  await page
    .getByTestId(/^glimpse-memory-/)
    .first()
    .click();
  await page.getByTestId("page-title").waitFor();
  expect(page.url()).toContain("/fact");
});

test("a channel shows its more button only under the mouse, and its menu opens below it", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("topic-add").click();
  await page.getByTestId("topic-add-input").fill("Travel");
  await page.getByTestId("topic-add-submit").click();
  await gone(page, "places");
  await page.getByTestId("menu").click();
  await settledBox(page.getByTestId("places"));
  expect(await page.getByTestId("topic-more-default").count()).toBe(0);
  await page.getByTestId("topic-default").hover();
  const more = await boxOf(page, "topic-more-default");
  await page.getByTestId("topic-more-default").click();
  await page.getByTestId("topic-menu-instructions").click({ trial: true });
  const row = await boxOf(page, "topic-menu-instructions");
  expect(row.y).toBeGreaterThanOrEqual(more.y + more.height);
});

test("the search opens from the button beside the menu", async () => {
  const page = await opened("/");
  await page.getByTestId("find").click();
  await page.waitForURL("**/find");
});

test("a page opens on a card over the chat, and a press beside it closes it", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-skills").click();
  await page.getByTestId("page-title").waitFor();
  expect(await page.getByTestId("composer-area").isVisible()).toBe(true);
  await page.mouse.click(20, DESKTOP.height / 2);
  await gone(page, "page-title");
});

async function openedSection(section: string) {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId(`section-${section}`).click();
  return page;
}

test("the settings fill the window, and Escape goes back one page at a time", async () => {
  const page = await openedSection("connectors");
  await page.getByTestId("connector-add").click();
  await page.getByTestId("connector-add-page").waitFor();
  await page.keyboard.press("Escape");
  await gone(page, "connector-add-page");
  expect(await page.getByTestId("connectors").isVisible()).toBe(true);
  await page.getByTestId("section-usage").click();
  await page.getByTestId("usage-totals").waitFor();
  await page.keyboard.press("Escape");
  await gone(page, "usage");
  expect(await page.getByTestId("composer-area").isVisible()).toBe(true);
});

test("a setting picked from its menu by the arrow keys is kept", async () => {
  const page = await openedSection("desk");
  const zone = page.getByTestId("setting-zone");
  const before = await zone.innerText();
  await zone.click();
  await page.getByTestId("setting-zone-search").fill("tokyo");
  await page.keyboard.press("Enter");
  await gone(page, "setting-zone-menu");
  expect(await zone.innerText()).not.toBe(before);
  await zone.click();
  await page.getByTestId("setting-zone-menu").waitFor();
  await page.keyboard.press("Escape");
  await gone(page, "setting-zone-menu");
  expect(await page.getByTestId("setting-page").last().isVisible()).toBe(true);
});

test("an arrow key pressed as a menu opens already moves in it", async () => {
  const page = await openedSection("desk");
  const language = page.getByTestId("setting-language");
  const before = await language.innerText();
  await language.evaluate((button) => {
    button.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    for (const key of ["ArrowDown", "Enter"]) {
      button.dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true }),
      );
    }
  });
  await gone(page, "setting-language-menu");
  expect(await language.innerText()).not.toBe(before);
});

test("a coding agent chosen for the conversation leaves no model to set", async () => {
  const page = await openedSection("model");
  const by = page.getByTestId("setting-chat_by");
  await by.click();
  await page.getByText("Codex", { exact: true }).click();
  await page.getByTestId("setting-chat_model").waitFor({ state: "detached" });
  await by.click();
  await page.getByTestId("setting-chat_by-menu").getByText("API").click();
  await page.getByTestId("setting-chat_model").waitFor();
});

test("the page takes the look and the theme picked for the PC", async () => {
  const page = await openedSection("desk");
  const canvas = async () =>
    await page
      .getByTestId("setting-page")
      .last()
      .evaluate((node) => getComputedStyle(node).backgroundColor);
  const around = async () =>
    await page.evaluate(() => {
      const { backgroundColor, colorScheme } = getComputedStyle(document.body);
      const bars = [
        ...document.querySelectorAll<HTMLMetaElement>("meta[name=theme-color]"),
      ];
      return {
        backgroundColor,
        colorScheme,
        bars: [...new Set(bars.map((bar) => bar.content))],
      };
    });
  const light = await canvas();
  await page.getByTestId("setting-look-dark").click();
  await expect.poll(canvas).not.toBe(light);
  const dark = await canvas();
  expect(await around()).toEqual({
    backgroundColor: dark,
    colorScheme: "dark",
    bars: [tokens.colors.acorn.dark.canvas],
  });
  await page.getByTestId("setting-theme-forest").click();
  await page.waitForEvent("load");
  await page.getByTestId("setting-page").last().waitFor();
  expect(await canvas()).not.toBe(dark);
});

test("the character's look changes from the wardrobe that opens under it", async () => {
  const page = await openedSection("profile");
  await page.getByTestId("setting-character").click();
  const looks = page.getByTestId("wardrobe").getByRole("radio");
  const other = looks.and(page.locator("[aria-checked=false]")).first();
  const id = (await other.getAttribute("data-testid")) ?? "";
  await other.click();
  await page
    .getByTestId(id)
    .first()
    .and(page.locator("[aria-checked=true]"))
    .waitFor();
});

test("a kept login opens where it stands, and is deleted from its row once asked", async () => {
  const page = await openedSection("vault");
  const row = page.getByTestId("vault-item-secret:bank");
  await row.click();
  await page.getByTestId("vault-value-input").waitFor();
  await row.click();
  await gone(page, "vault-value-input");
  await row.hover();
  await page.getByTestId("vault-remove-secret:bank").click();
  await page.getByTestId("vault-remove-secret:bank-yes").click();
  await gone(page, "vault-item-secret:bank");
});

test("a messenger turned on shows how to link it, and one turned off folds away", async () => {
  const page = await openedSection("messengers");
  await page.getByTestId("setting-slack").click();
  await page.getByTestId("setting-slack:owner").fill("U012AB3CD");
  await page.getByTestId("setting-slack:bot").fill("example");
  await page.keyboard.press("Tab");
  expect(await page.getByRole("link", { name: "slack.example" }).count()).toBe(
    1,
  );
  expect(await page.getByTestId("setting-slack:owner").inputValue()).toBe(
    "U012AB3CD",
  );
  expect(await page.getByTestId("setting-slack:bot").inputValue()).toBe("");
  await page.getByTestId("setting-slack").click();
  await gone(page, "setting-slack:owner");
});

test("a runner is added from the menu of kinds, signed in, and changed where it stands", async () => {
  const page = await openedSection("sub-sessions");
  await page.getByTestId("runner-add").click();
  await page.getByTestId("pick-codex").click();
  const form = page.getByTestId("runner-form");
  await form.getByTestId("runner-name").fill("Night shift");
  await form.getByTestId("runner-model").fill("own-model");
  await form.getByTestId("runner-name").focus();
  await form
    .locator('[data-testid="runner-model"][value="own-model"]')
    .waitFor();
  await form.getByTestId("runner-account-add").click();
  expect(await form.getByTestId("runner-code").innerText()).toBe("ABCD-1234");
  await form.getByTestId("runner-login-cancel").click();
  await form.getByTestId("runner-save").click();
  await gone(page, "runner-form");
  await page.getByRole("button", { name: "Night shift", exact: true }).click();
  expect(await form.getByTestId("runner-name").inputValue()).toBe(
    "Night shift",
  );
  await page.getByRole("button", { name: "Night shift", exact: true }).click();
  await gone(page, "runner-form");
});

test("a new device is invited by a code and its picture, and a linked one is unlinked", async () => {
  const page = await openedSection("devices");
  await page.getByTestId("device-add").click();
  await page.getByTestId("device-qr").waitFor();
  await page.getByTestId("device-guest-browser").click();
  await page.getByText("http://100.64.0.7:47820/#x", { exact: true }).waitFor();
  await page.getByTestId("device-revoke").click();
  await gone(page, "device-invite");
  await page.getByTestId("device-browser").hover();
  await page.getByTestId("device-remove-browser").click();
  await page.getByTestId("device-remove-browser-yes").click();
  await gone(page, "device-browser");
  expect(await page.getByTestId("device-laptop").count()).toBe(1);
});

test("a connector is changed where it stands", async () => {
  const page = await openedSection("connectors");
  await page.getByTestId("connector-item-mcp:notion").click();
  const fold = page.getByTestId("connector-item-page");
  await fold.getByTestId("connector-ask-row").click();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await fold.getByTestId("connector-save").click();
  await gone(page, "connector-item-page");
});

test("a press beside a page with a form keeps what is being filled in", async () => {
  const page = await opened("/vault");
  await page.getByTestId("vault-item-secret:bank").click();
  await page.getByTestId("vault-value-input").fill("half");
  await page.mouse.click(20, DESKTOP.height / 2);
  expect(await page.getByTestId("vault-value-input").inputValue()).toBe("half");
});

test("Escape keeps the instructions being written, as leaving the field does", async () => {
  const page = await openedSection("profile");
  const field = page.getByTestId("setting-instructions");
  await field.fill("Answer in short.");
  await page.keyboard.press("Escape");
  await gone(page, "setting-instructions");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  expect(await field.inputValue()).toBe("Answer in short.");
});

test("a dialog opens in the middle in place of the drawer, and Escape closes it alone", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId("topic-add").click();
  await page.getByTestId("topic-add-input").waitFor();
  await gone(page, "places");
  const field = await boxOf(page, "topic-add-input");
  expect(field.width).toBeLessThan(size.walk);
  expect(await middle(page, "topic-add-input")).toBe(DESKTOP.width / 2);
  await page.keyboard.press("Escape");
  await gone(page, "topic-add-input");
  expect(await page.getByTestId("composer").isVisible()).toBe(true);
});

test("a job opens in its card, and folds again", async () => {
  const page = await opened("/");
  await page.getByTestId("composer").fill(SAMPLE_JOB_ASK);
  await page.keyboard.press("Enter");
  await page.getByTestId("job").click();
  await page.getByTestId("job-details").waitFor();
  expect(await page.getByTestId("job-sheet").count()).toBe(0);
  await page.getByTestId("job").click();
  await gone(page, "job-details");
});

async function asks(text: string) {
  const page = await opened("/");
  await page.getByTestId("composer").fill(text);
  await page.keyboard.press("Enter");
  return page;
}

test("a long result unfolds in its card, and the card shows its time under the mouse", async () => {
  const page = await asks(SAMPLE_LONG_ASK);
  const allow = page.getByTestId("allow");
  const buttons = [await settledBox(page.getByTestId("decline"))];
  buttons.push(await settledBox(allow));
  const card = await boxOf(page, "ask");
  expect(buttons[0]?.x).toBeGreaterThan(card.x + card.width / 2);
  await allow.click();
  await page.getByTestId("long-open").first().waitFor();
  const before = await boxOf(page, "ask");
  await page.getByTestId("long-open").last().click();
  expect(await page.getByTestId("long-sheet").count()).toBe(0);
  expect((await boxOf(page, "ask")).height).toBeGreaterThan(before.height);
});

test("a failed answer offers to try again, and its details open in the card", async () => {
  const page = await asks(SAMPLE_FAILURE_ASK);
  await page.getByTestId("failed-details").click();
  await page.getByTestId("failed-detail").waitFor();
  await page.getByTestId("retry").click({ trial: true });
  expect(await page.getByTestId("failed-settings").count()).toBe(0);
});

test("Enter in the last field of a card keeps what is typed", async () => {
  const page = await asks(SAMPLE_FORM_ASK);
  const [field] = SAMPLE_FORM.fields;
  await page.getByTestId(`form-${field?.id}`).fill("t0ken");
  await page.keyboard.press("Enter");
  await page.getByTestId("form-came").waitFor();
});

test("the search picks a line by the arrow keys and shows it in the chat's place", async () => {
  const page = await opened("/");
  await page.getByTestId("find").click();
  await page.getByTestId("find-input").fill("점심에");
  await page.getByTestId("find-hit").first().waitFor();
  const card = await boxOf(page, "find-card");
  expect(card.x + card.width / 2).toBe(DESKTOP.width / 2);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await page.getByTestId("stretch").waitFor();
  await gone(page, "find-card");
  expect(await read(page.getByTestId("find-mark").first())).toBe("점심에");
  expect(await page.getByTestId("composer").isVisible()).toBe(true);
  await page.getByTestId("to-latest").click();
  await gone(page, "stretch");
});

test("the parts of the memory stay beside a search", async () => {
  const page = await openedPlace("memory");
  const parts = page.getByTestId(/^memory-part-/);
  await parts.first().waitFor();
  const shown = await parts.count();
  expect(shown).toBeGreaterThan(0);
  await page.getByTestId("memory-search").fill("zzz");
  await page.waitForTimeout(300);
  expect(await parts.count()).toBe(shown);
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

async function openedPlace(place: string) {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page.getByTestId(`place-${place}`).click();
  await page.getByTestId("page-title").waitFor();
  return page;
}

test("the routines are a table, where one turns off and another is deleted once asked", async () => {
  const page = await openedPlace("routines");
  expect((await boxOf(page, "routines")).width).toBeLessThanOrEqual(size.kept);
  const [first, second] = SAMPLE_ROUTINES.routines;
  const turn = page.getByTestId(`routine-switch-${first?.id}`);
  expect(await turn.getAttribute("aria-checked")).toBe("true");
  await turn.click();
  await page
    .locator(
      `[data-testid="routine-switch-${first?.id}"][aria-checked="false"]`,
    )
    .waitFor();
  await page.getByTestId(`routine-${second?.id}`).hover();
  await page.getByTestId(`routine-remove-${second?.id}`).click();
  await page.getByTestId(`routine-remove-${second?.id}-yes`).click();
  await gone(page, `routine-${second?.id}`);
});

test("a routine opened from the drawer is marked on its page", async () => {
  const page = await opened("/");
  await page.getByTestId("menu").click();
  await page
    .getByTestId(/^glimpse-routines-/)
    .first()
    .click();
  await page.getByTestId("routines").waitFor();
  expect(new URL(page.url()).searchParams.get("id")).not.toBeNull();
});

test("the skills narrow by a search, and a skill leads to its text and back", async () => {
  const page = await openedPlace("skills");
  await page.getByTestId("skills-search").fill("receipts");
  await gone(page, "skill-weekly-schedule");
  await page.getByTestId("skill-shop-receipts").click();
  await page.getByTestId("skill-body").waitFor();
  await page.getByTestId("skill-file").first().click();
  await page.getByTestId("skill-file-text").waitFor();
  await page.getByTestId("back").filter({ visible: true }).click();
  await gone(page, "skill-body");
  expect(await page.getByTestId("skill-shop-receipts").isVisible()).toBe(true);
});

test("a skill is deleted from its row once asked", async () => {
  const page = await openedPlace("skills");
  await page.getByTestId("skill-shop-receipts").hover();
  await page.getByTestId("skill-remove-shop-receipts").click();
  await page.getByTestId("skill-remove-shop-receipts-yes").click();
  await gone(page, "skill-shop-receipts");
});

test("the close button leaves an opened skill for the talk", async () => {
  const page = await openedPlace("skills");
  await page.getByTestId("skill-shop-receipts").click();
  await page.getByTestId("skill-body").waitFor();
  await page.getByTestId("close").filter({ visible: true }).click();
  await page.waitForURL((url) => url.pathname === "/");
  await gone(page, "page-title");
});

test("the memory turns to a part beside it, and a fact opens where it stands", async () => {
  const page = await openedPlace("memory");
  await page.getByTestId("fact-f3").click();
  await page.getByTestId("fact-heard").first().waitFor();
  await page.getByTestId("fact-undo-f6").click();
  await gone(page, "fact-undo-f6");
  await page.getByTestId("memory-part-work").click();
  await page.getByTestId("memory-section-e1").waitFor();
  expect(await page.getByTestId("fact-page").count()).toBe(0);
});

test("a memory a fact replaced opens beside it, and a search lists what it finds", async () => {
  const page = await openedPlace("memory");
  await page.getByTestId("fact-f3").click();
  await page.getByTestId("fact-around-f0").click();
  await page.getByTestId("fact-around-f3").waitFor();
  await page.getByTestId("memory-search").fill("판교");
  await gone(page, "memory-section-day-0");
  await page.getByTestId("fact-f3").waitFor();
});

test("a memory is deleted from its row once asked", async () => {
  const page = await openedPlace("memory");
  await page.getByTestId("fact-f3").hover();
  await page.getByTestId("fact-forget-f3").click();
  await page.getByTestId("fact-forget-yes").click();
  await gone(page, "fact-f3");
});

test("a skill's text is changed where it stands, and a refused one says why", async () => {
  const page = await openedPlace("skills");
  await page.getByTestId("skill-shop-receipts").click();
  await page.getByTestId("skill-edit").click();
  const field = page.getByTestId("skill-field");
  expect(await page.getByTestId("skill-remove").count()).toBe(0);
  await field.fill("");
  await page.getByTestId("skill-save").click();
  await page.getByTestId("skill-refused").waitFor();
  await field.fill("Open the orders first.");
  await page.keyboard.press("Control+s");
  await field.waitFor({ state: "detached" });
  expect(await page.getByTestId("skill-body").innerText()).toContain(
    "Open the orders first.",
  );
});

test("leaving a changed skill asks first, by Escape as by the back button", async () => {
  const page = await openedPlace("skills");
  await page.getByTestId("skill-shop-receipts").click();
  await page.getByTestId("skill-edit").click();
  await page.keyboard.press("Escape");
  await page.getByTestId("skill-field").waitFor({ state: "detached" });
  await page.getByTestId("skill-edit").click();
  await page.getByTestId("skill-field").fill("half");
  await page.keyboard.press("Escape");
  await page.getByTestId("skill-discard-no").click();
  expect(await page.getByTestId("skill-field").inputValue()).toBe("half");
  await page.getByTestId("back").last().click();
  await page.getByTestId("skill-discard-yes").click();
  await gone(page, "skill-page");
});

test("a heading opens to its other names and groups, and one is split off there", async () => {
  const page = await openedPlace("memory");
  await page.getByTestId("memory-part-work").click();
  await page.getByTestId("memory-heading-e1").click();
  await page.getByTestId("memory-joined").getByText("우리 회사").waitFor();
  await page.getByTestId("memory-undo-a1").click();
  await page.getByText("우리 회사").waitFor({ state: "detached" });
  await page.getByTestId("memory-undo-거래처").click();
  await page.getByTestId("memory-joined").waitFor({ state: "detached" });
});

test("a connector signs in from the page, and the address the browser ended at is handed back", async () => {
  const page = await openedSection("connectors");
  await page.getByTestId("connector-login-notion").click();
  const signing = page.getByTestId("connector-signing");
  await page.getByTestId("connector-url").waitFor();
  await page.getByTestId("connector-back-input").fill("elsewhere");
  await page.getByTestId("connector-back-enter").click();
  await signing.waitFor();
  await page
    .getByTestId("connector-back-input")
    .fill("http://127.0.0.1:4000/callback?code=1");
  await page.getByTestId("connector-back-enter").click();
  await gone(page, "connector-signing");
  await gone(page, "connector-login-notion");
});

test("a connector that signs in first is added once the sign-in is done", async () => {
  const page = await openedSection("connectors");
  await page.getByTestId("connector-add").click();
  await page.getByTestId("connector-preset-linear").click();
  expect(await page.getByTestId("connector-token-input").count()).toBe(0);
  await page.getByTestId("connector-save").click();
  await page.getByTestId("connector-signing-cancel").click();
  await page.getByTestId("connector-save").click();
  await page
    .getByTestId("connector-back-input")
    .fill("http://127.0.0.1:4000/callback?code=1");
  await page.getByTestId("connector-back-enter").click();
  await page.getByTestId("connector-item-mcp:linear").waitFor();
});

test("a card that asks to connect signs in from the page and closes once that is done", async () => {
  const page = await opened("/");
  await page.getByTestId("composer").fill("노션 연결해 줘");
  await page.keyboard.press("Enter");
  await page.getByTestId("form-keep").click();
  await page.getByTestId("connector-url").waitFor();
  expect(await page.getByTestId("form-later").count()).toBe(0);
  await page.getByTestId("connector-signing-cancel").click();
  await page.getByTestId("form-keep").click();
  await page
    .getByTestId("connector-back-input")
    .fill("http://127.0.0.1:4000/callback?code=1");
  await page.getByTestId("connector-back-enter").click();
  await page.getByTestId("form-came").waitFor();
  await gone(page, "connector-signing");
});
