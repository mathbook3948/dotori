import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Locator, Page } from "playwright";
import { build, DESKTOP, PHONE, start, type Web } from "../tools/web";
import {
  SAMPLE_ASK,
  SAMPLE_BROWSER_DONE,
  SAMPLE_CONFIRM,
  SAMPLE_HELD,
  SAMPLE_FILL_ASK,
  SAMPLE_FILLED,
  SAMPLE_KEPT_ASK,
  SAMPLE_PAGE_ASK,
  SAMPLE_SITE_LOGIN_ASK,
  SAMPLE_CARD_ASK,
  SAMPLE_CHANNEL,
  SAMPLE_CHANNEL_ASK,
  SAMPLE_CHANNEL_TOLD,
  SAMPLE_CODE_ASK,
  SAMPLE_FAILURE_ASK,
  SAMPLE_FAILURE_DETAIL,
  SAMPLE_FORM_ASK,
  SAMPLE_FORM_KEPT,
  SAMPLE_JOB_BRIEF,
  SAMPLE_JOB_RAN,
  SAMPLE_JOB_ASK,
  SAMPLE_JOB_BACK,
  SAMPLE_JOB_LIMIT_ASK,
  SAMPLE_JOB_TOLD,
  SAMPLE_JOB_STEPS,
  SAMPLE_JOB_TITLE,
  SAMPLE_LINK_ADDRESS,
  SAMPLE_LINK_ASK,
  SAMPLE_LINK_CODE,
  SAMPLE_LINK_PAGE,
  SAMPLE_FILES,
  SAMPLE_FILES_ASK,
  SAMPLE_PICTURES_ASK,
  SAMPLE_GOT,
  SAMPLE_RETRIED,
  SAMPLE_ROOM_NAME,
  SAMPLE_QUOTE_ANSWERS,
  SAMPLE_QUOTE_ASK,
  SAMPLE_ROUTINE,
  SAMPLE_ROUTINE_TOLD,
  SAMPLE_ROUTINES,
  SAMPLE_FACTS,
  SAMPLE_NO_MATCH,
  SAMPLE_SKILL,
  SAMPLE_USAGE,
  SAMPLE_SKILLS,
  SAMPLE_TRAFFIC_ASK,
  SAMPLE_TRAFFIC_ASKED,
  SAMPLE_TRAFFIC_TOLD,
  SAMPLE_SENT,
  SAMPLE_LONG_ASK,
  SAMPLE_LONG_SAID,
  SAMPLE_SHELL_ASK,
  SAMPLE_SHELL_SAID,
  SAMPLE_THINK,
  SAMPLE_PERSONA,
  SAMPLE_PERSONA_ASK,
  SAMPLE_WRAP_ASK,
} from "../src/link/sample";
import { SAMPLE_SETTINGS } from "../src/link/samplesettings";
import { SHOWN_FIRST } from "../src/chat/follow";
import { tokens } from "../src/theme.gen";
import { GLOW_MS } from "../src/chat/store";
import { RETRY_MS } from "../src/pc/store";
import { filled, wordsFor } from "../src/words";
import {
  FULL_PULL,
  dragRow,
  drawnAs,
  finger,
  hold,
  holdThenPull,
  middleOf,
  read,
  said,
  say,
  slide,
  swipe,
  settledBox,
} from "../tools/touch";

const HOME_BAR = 34;

let web: Web | null = null;

async function opened(scheme: "light" | "dark") {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  return await web.open("/", { scheme, scale: 1 });
}

function saying(page: Page, text: string) {
  return page.getByTestId("line").filter({
    has: page.getByTestId("said").getByText(drawnAs(text), { exact: true }),
  });
}

async function across(part: Locator) {
  const box = await part.boundingBox();
  return { width: box?.width ?? 0, right: (box?.x ?? 0) + (box?.width ?? 0) };
}

function bubbleOf(line: Locator) {
  return line.getByTestId("said").locator("..");
}

async function inView(page: Page, line: Locator) {
  const box = await line.boundingBox();
  const height = page.viewportSize()?.height ?? 0;
  return box !== null && box.y >= 0 && box.y + box.height <= height;
}

async function soon(check: () => Promise<boolean>) {
  for (let tries = 0; tries < 40; tries += 1) {
    if (await check()) {
      return true;
    }
    await Bun.sleep(50);
  }
  return false;
}

async function talked(page: Page, ...lines: string[]) {
  for (const line of lines) {
    await say(page, line);
  }
}

const ROWS = Array.from(
  { length: 60 },
  (_, n) => `row ${n + 1} of a list that runs on and on`,
);

beforeAll(async () => {
  await build();
  web = await start();
}, 180_000);

afterAll(async () => {
  await web?.close();
});

test("a sent line shows at once and the answer follows below it", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill("안녕");
  await page.getByTestId("send").click();
  expect(await page.getByTestId("composer").inputValue()).toBe("");
  await page.getByTestId("line").nth(1).waitFor();
  expect(await said(page)).toEqual(["안녕", "안녕?"]);
});

test("blank words cannot be sent", async () => {
  const page = await opened("dark");
  await page.getByTestId("composer").fill("   ");
  expect(await page.getByTestId("send").isDisabled()).toBe(true);
  await page.getByTestId("composer").fill("hi");
  expect(await page.getByTestId("send").isDisabled()).toBe(false);
});

test("pulling a line to the left answers it, and the answer carries its quote", async () => {
  const page = await opened("light");
  await talked(page, "점심 뭐 먹지");
  await swipe(page, 1);
  await page.getByTestId("replying").waitFor();
  expect(await read(page.getByTestId("replying"))).toContain("점심 뭐 먹지?");
  await say(page, "김밥");
  expect(await page.getByTestId("replying").count()).toBe(0);
  const answer = saying(page, "김밥");
  expect(await read(answer.getByTestId("quote"))).toContain("점심 뭐 먹지?");
});

test("a message that answers a line is as wide as its own words, and its quote ends where it ends", async () => {
  const page = await opened("light");
  const words = SAMPLE_QUOTE_ANSWERS[0] ?? "";
  await say(page, words);
  const plain = await across(bubbleOf(saying(page, words)));
  await say(page, SAMPLE_QUOTE_ASK);
  await page
    .getByTestId("quote")
    .nth(SAMPLE_QUOTE_ANSWERS.length - 1)
    .waitFor();
  const answer = page
    .getByTestId("line")
    .filter({ has: page.getByTestId("quote") })
    .first();
  const bubble = await across(bubbleOf(answer));
  const quote = await across(answer.getByTestId("quote"));
  expect(bubble.width).toBeCloseTo(plain.width, 0);
  expect(quote.width).toBeGreaterThan(bubble.width);
  expect(quote.right).toBeCloseTo(bubble.right, 0);
});

test("a quote too long for its line loses its words, never the speaker's name", async () => {
  const page = await opened("light");
  await say(page, SAMPLE_QUOTE_ASK);
  const quote = page.getByTestId("quote").first();
  await quote.waitFor();
  const words = quote.locator("[dir=auto]").last();
  expect(
    await words.evaluate((text) => text.scrollWidth > text.clientWidth),
  ).toBe(true);
  const name = await across(words.locator("span"));
  const shown = await across(words);
  expect(name.width).toBeGreaterThan(0);
  expect(name.right).toBeLessThan(shown.right);
});

test("pulling the empty space beside a reply answers it, even where the hidden to-latest button sits", async () => {
  const page = await opened("light");
  await talked(page, "내일 아침 일정 알려 줘");
  await swipe(page, 1, FULL_PULL, "beside");
  await page.getByTestId("replying").waitFor();
  expect(await read(page.getByTestId("replying"))).toContain(
    "내일 아침 일정 알려 줘?",
  );
});

test("pulling the empty space beside an own line answers it", async () => {
  const page = await opened("dark");
  await talked(page, "hi");
  await swipe(page, 0, FULL_PULL, "beside");
  await page.getByTestId("replying").waitFor();
  expect(await read(page.getByTestId("replying"))).toContain("hi");
  expect(await read(page.getByTestId("replying"))).not.toContain("hi?");
});

test("pulling a line to the right does not answer it", async () => {
  const page = await opened("light");
  await talked(page, "hi");
  await swipe(page, 1, -FULL_PULL);
  await swipe(page, 1, -FULL_PULL, "beside");
  expect(await page.getByTestId("replying").count()).toBe(0);
});

test("a held line opens its menu and the pull after it does not answer", async () => {
  const page = await opened("light");
  await talked(page, "hi");
  await holdThenPull(page, 1);
  await page.getByTestId("line-menu").waitFor();
  expect(await page.getByTestId("replying").count()).toBe(0);
});

test("a screen reader hears each line as one, with who said it", async () => {
  const page = await opened("light");
  await talked(page, "hi");
  const lines = page.getByTestId("line");
  expect(await lines.nth(0).getAttribute("aria-label")).toBe(
    `${wordsFor("ko").me}, hi`,
  );
  expect(await lines.nth(1).getAttribute("aria-label")).toEndWith(", hi?");
});

test("a short pull does not answer the line", async () => {
  const page = await opened("light");
  await talked(page, "hi");
  await swipe(page, 1, 20);
  expect(await page.getByTestId("replying").count()).toBe(0);
});

test("the answer to a line can be dropped before sending", async () => {
  const page = await opened("dark");
  await talked(page, "hi");
  await swipe(page, 0);
  await page.getByTestId("reply-off").click();
  expect(await page.getByTestId("replying").count()).toBe(0);
});

test("holding a line opens its menu, and the menu answers it", async () => {
  const page = await opened("light");
  await talked(page, "hello");
  await hold(page, 1);
  await page.getByTestId("line-menu").waitFor();
  await page.getByTestId("menu-reply").click();
  expect(await page.getByTestId("line-menu").count()).toBe(0);
  expect(await read(page.getByTestId("replying"))).toContain("hello?");
});

async function placeOf(page: Page, id: string) {
  const box = await page.getByTestId(id).boundingBox();
  if (box === null) {
    throw new Error(`${id} is not drawn`);
  }
  return box;
}

async function atRest(page: Page, id: string) {
  let before = await placeOf(page, id);
  await soon(async () => {
    await Bun.sleep(100);
    const now = await placeOf(page, id);
    const still = now.y === before.y && now.height === before.height;
    before = now;
    return still;
  });
  return before;
}

test("a held bubble and its menu stay apart, both on the screen", async () => {
  const page = await opened("light");
  const height = page.viewportSize()?.height ?? 0;
  await talked(page, "hi", ROWS.slice(0, 16).join("\n"));
  for (const n of [0, 1, 2, 3]) {
    await hold(page, n);
    const menu = await atRest(page, "held-menu");
    const lifted = await atRest(page, "lifted");
    expect(menu.y).toBeGreaterThanOrEqual(0);
    expect(menu.y + menu.height).toBeLessThanOrEqual(height);
    expect(lifted.y).toBeGreaterThanOrEqual(0);
    expect(lifted.y + lifted.height).toBeLessThanOrEqual(height);
    expect(
      menu.y >= lifted.y + lifted.height || menu.y + menu.height <= lifted.y,
    ).toBe(true);
    await page.getByTestId("scrim").click({ position: { x: 10, y: 10 } });
  }
}, 20_000);

test("a bubble taller than the screen opens its menu by the finger, and a tap on the bubble closes it", async () => {
  const page = await opened("dark");
  const height = page.viewportSize()?.height ?? 0;
  await talked(page, ROWS.join("\n"));
  for (const n of [0, 1]) {
    const finger = await middleOf(page, n);
    await hold(page, n);
    const menu = await atRest(page, "held-menu");
    expect(menu.y).toBeGreaterThanOrEqual(0);
    expect(menu.y + menu.height).toBeLessThanOrEqual(height);
    expect(menu.x).toBeLessThan(finger.x);
    expect(menu.x + menu.width).toBeGreaterThan(finger.x);
    expect(Math.abs(menu.y - finger.y)).toBeLessThan(40);
    await page.mouse.click(finger.x, finger.y - 80);
    expect(await page.getByTestId("line-menu").count()).toBe(0);
  }
}, 20_000);

test("the menu copies the line and closes on a tap outside", async () => {
  const page = await opened("light");
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await talked(page, "copy me");
  await hold(page, 0);
  await page.getByTestId("menu-copy").click();
  expect(await page.getByTestId("line-menu").count()).toBe(0);
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    "copy me",
  );
  await hold(page, 0);
  await page.getByTestId("scrim").click({ position: { x: 10, y: 10 } });
  expect(await page.getByTestId("line-menu").count()).toBe(0);
});

test("the menu hands the line to the system's share sheet", async () => {
  const page = await opened("light");
  await page.evaluate(() => {
    Reflect.set(navigator, "share", (data: { text?: string }) => {
      Reflect.set(document.body.dataset, "shared", data.text ?? "");
      return Promise.resolve();
    });
  });
  await talked(page, "share me");
  await hold(page, 0);
  await page.getByTestId("menu-share").click();
  expect(await page.getByTestId("line-menu").count()).toBe(0);
  expect(await page.evaluate(() => document.body.dataset["shared"])).toBe(
    "share me",
  );
});

test("the button to the latest line fades in when reading back and out at the bottom", async () => {
  const page = await opened("light");
  await talked(page, "first", "long ".repeat(400));
  const button = page.getByTestId("to-latest");
  const place = page.getByTestId("to-latest-place");
  const drawn = (property: "opacity" | "pointerEvents") =>
    place.evaluate((node, name) => getComputedStyle(node)[name], property);
  expect(await soon(async () => (await drawn("opacity")) === "0")).toBe(true);
  expect(await drawn("pointerEvents")).toBe("none");
  await saying(page, "first").scrollIntoViewIfNeeded();
  expect(await soon(async () => (await drawn("opacity")) === "1")).toBe(true);
  await button.click();
  expect(await soon(async () => (await drawn("opacity")) === "0")).toBe(true);
  expect(await drawn("pointerEvents")).toBe("none");
});

test("the lines run on under the composer, and the latest one stops above it", async () => {
  const page = await opened("light");
  await talked(page, "first", "long ".repeat(400), "last");
  const composer = await page.getByTestId("composer-area").boundingBox();
  const list = await page.getByTestId("lines").boundingBox();
  if (composer === null || list === null) {
    throw new Error("the chat is not drawn");
  }
  expect(list.y + list.height).toBeGreaterThan(composer.y);
  expect(
    await soon(async () => {
      const latest = await saying(page, "last").last().boundingBox();
      return latest !== null && latest.y + latest.height <= composer.y;
    }),
  ).toBe(true);
});

test("lines that land while the chat glides down still bring it to the latest", async () => {
  const page = await opened("light");
  await talked(page, "long ".repeat(400));
  for (const line of ["one", "two", "three", "four"]) {
    await page.getByTestId("composer").fill(line);
    await page.getByTestId("send").click();
  }
  await saying(page, "four?").waitFor();
  const composer = await page.getByTestId("composer-area").boundingBox();
  if (composer === null) {
    throw new Error("the chat is not drawn");
  }
  expect(
    await soon(async () => {
      const latest = await saying(page, "four?").boundingBox();
      return latest !== null && latest.y + latest.height <= composer.y;
    }),
  ).toBe(true);
});

async function fingered(
  page: Page,
  kind: "touchstart" | "touchmove" | "touchend" | "touchcancel",
) {
  await page.getByTestId("lines").evaluate((list, kind) => {
    const box = list.getBoundingClientRect();
    const finger = new Touch({
      identifier: 1,
      target: list,
      clientX: box.left + box.width / 2,
      clientY: box.top + box.height / 2,
    });
    list.dispatchEvent(
      new TouchEvent(kind, {
        bubbles: true,
        cancelable: true,
        touches: kind === "touchend" || kind === "touchcancel" ? [] : [finger],
        changedTouches: [finger],
      }),
    );
  }, kind);
}

async function scrolledTo(page: Page): Promise<number> {
  return await page.getByTestId("lines").evaluate((list) => list.scrollTop);
}

test.each(["touchend", "touchcancel"] as const)(
  "the chat stays under a finger that holds it while lines land, and goes to the latest after %s",
  async (lets) => {
    const page = await opened("light");
    await talked(page, "long ".repeat(400));
    await page.getByTestId("composer").fill(SAMPLE_JOB_ASK);
    await page.getByTestId("send").click();
    await saying(page, SAMPLE_JOB_TOLD).waitFor();
    const told = await soon(async () =>
      inView(page, saying(page, SAMPLE_JOB_TOLD)),
    );
    expect(told).toBe(true);
    await Bun.sleep(500);
    await fingered(page, "touchstart");
    await fingered(page, "touchmove");
    const held = await scrolledTo(page);
    await saying(page, SAMPLE_JOB_BACK).waitFor({ timeout: 15_000 });
    await Bun.sleep(500);
    expect(await scrolledTo(page)).toBe(held);
    await fingered(page, lets);
    expect(
      await soon(async () => inView(page, saying(page, SAMPLE_JOB_BACK))),
    ).toBe(true);
  },
  30_000,
);

test("a finger on what was said scrolls the chat up and down, and pulls a line aside to answer it", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?backlog=60", { scheme: "dark", scale: 1 });
  const line = page.getByTestId("said").nth(-4);
  await line.waitFor();
  const on = async () => {
    const box = await settledBox(line);
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  const latest = await scrolledTo(page);
  await finger(page, await on(), { y: 200 });
  expect(await soon(async () => (await scrolledTo(page)) < latest - 100)).toBe(
    true,
  );
  const up = await scrolledTo(page);
  await finger(page, await on(), { y: -150 });
  expect(await soon(async () => (await scrolledTo(page)) > up + 50)).toBe(true);
  expect(await page.getByTestId("replying").count()).toBe(0);
  await finger(page, await on(), { x: -FULL_PULL });
  await page.getByTestId("replying").waitFor();
});

test("the words of a held line and what opens over them are not picked as text by a finger", async () => {
  const page = await opened("dark");
  await say(page, "hello");
  const picked = async (words: Locator) =>
    await words.evaluate((drawn) => getComputedStyle(drawn).userSelect);
  const { x, y } = await middleOf(page, 1);
  await finger(page, { x, y }, {}, 800);
  await page.getByTestId("lifted").waitFor();
  expect(await picked(page.getByTestId("lifted").getByText("hello?"))).toBe(
    "none",
  );
  expect(await picked(page.getByTestId("held-menu"))).toBe("none");
  expect(await picked(page.getByTestId("composer"))).toBe("text");
});

test("the menu button and the glass under the assistant's picture start at one height", async () => {
  const page = await opened("light");
  const plate = await page.getByTestId("plate").boundingBox();
  const menu = await page.getByTestId("menu-glass").boundingBox();
  expect(plate).not.toBeNull();
  expect(menu).not.toBeNull();
  if (plate !== null && menu !== null) {
    expect(menu.y).toBeCloseTo(plate.y, 0);
  }
});

test("the head, the menu and quotes take the name the PC gives the assistant", async () => {
  const page = await opened("light");
  await say(page, "hello");
  await page.getByTestId("composer").fill(SAMPLE_PERSONA_ASK);
  await page.getByTestId("send").click();
  const head = page.getByTestId("head");
  await head.getByText(SAMPLE_PERSONA.name, { exact: true }).waitFor();
  await swipe(page, 1);
  expect(await read(page.getByTestId("replying"))).toContain(
    SAMPLE_PERSONA.name,
  );
  await page.getByTestId("menu").click();
  await page
    .getByTestId("places")
    .getByText(SAMPLE_PERSONA.name, { exact: true })
    .first()
    .waitFor();
});

test("a quote leads back to the line it answers", async () => {
  const page = await opened("light");
  await talked(page, "first", "long ".repeat(400));
  await swipe(page, 1);
  await say(page, "answer");
  const quoted = saying(page, "first?");
  expect(await inView(page, quoted)).toBe(false);
  await saying(page, "answer").getByTestId("quote").click();
  expect(await soon(() => inView(page, quoted))).toBe(true);
  expect(await quoted.getByTestId("sought").count()).toBe(1);
  expect(await page.getByTestId("sought").count()).toBe(1);
  await Bun.sleep(GLOW_MS + 200);
  expect(await page.getByTestId("sought").count()).toBe(0);
}, 15_000);

test("a reply is drawn from its blocks: heading, list, code and table", async () => {
  const page = await opened("light");
  await say(page, SAMPLE_ASK);
  await page.getByText(drawnAs("걸리는 시간"), { exact: true }).waitFor();
  const reply = page.getByTestId("said").last();
  const text = await read(reply);
  expect(text).toContain("내일 할 일");
  expect(text).not.toContain("**");
  expect(text).not.toContain("|");
  expect(text).toContain("알람 7:00");
  const time = reply.getByText(drawnAs("30분"), { exact: true });
  const head = reply.getByText(drawnAs("걸리는 시간"), { exact: true });
  const right = async (locator: Locator) => {
    const box = await locator.boundingBox();
    return box === null ? 0 : box.x + box.width;
  };
  expect(Math.abs((await right(time)) - (await right(head)))).toBeLessThan(2);
});

test("code in a reply stands on even rows, apart from the row above, with what follows it held close", async () => {
  const page = await opened("light");
  await say(page, SAMPLE_CODE_ASK);
  const reply = page.getByTestId("said").last();
  await reply.getByText("e5520b9").waitFor();
  const boxOf = async (text: string) => {
    const box = await reply
      .getByTestId("inline-code")
      .filter({ hasText: text })
      .first()
      .boundingBox();
    if (box === null) {
      throw new Error(`${text} is not drawn`);
    }
    return box;
  };
  const above = await boxOf("4f1c2ab");
  const below = await boxOf("7ae61f4");
  expect(below.x).toBe(above.x);
  expect(below.height).toBe(above.height);
  expect(below.y - (above.y + above.height)).toBeGreaterThan(1);
  const code = await boxOf("1d94c7e");
  const joined = await reply
    .getByText("로", { exact: true })
    .first()
    .boundingBox();
  expect(Math.abs((joined?.x ?? 0) - (code.x + code.width))).toBeLessThan(1);
  const bubble = await reply.boundingBox();
  const file = await boxOf("spring-menu-final.png");
  expect(file.x + file.width).toBeLessThanOrEqual(
    (bubble?.x ?? 0) + (bubble?.width ?? 0),
  );
});

test("dotori at work shows a thinking bubble until the answer comes", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_THINK);
  await page.getByTestId("send").click();
  await page.getByTestId("thinking").waitFor();
  await page.getByTestId("composer").fill("뭐 해");
  await page.getByTestId("send").click();
  await page.getByTestId("thinking").waitFor({ state: "detached" });
  expect(await said(page)).toEqual([SAMPLE_THINK, "뭐 해", "뭐 해?"]);
});

test("the thinking bubble keeps the place a reply keeps, above the composer and from the edge", async () => {
  const page = await opened("light");
  const above = async (locator: Locator) => {
    const box = await locator.boundingBox();
    const composer = await page.getByTestId("composer-area").boundingBox();
    return box === null || composer === null
      ? Number.NaN
      : composer.y - (box.y + box.height);
  };
  await page.getByTestId("composer").fill(SAMPLE_THINK);
  await page.getByTestId("send").click();
  const thinking = page.getByTestId("thinking");
  await thinking.waitFor();
  const waiting = await above(thinking);
  const waitingLeft = (await thinking.boundingBox())?.x ?? Number.NaN;
  await page.getByTestId("composer").fill("뭐 해");
  await page.getByTestId("send").click();
  await thinking.waitFor({ state: "detached" });
  const reply = saying(page, "뭐 해?").getByTestId("said").locator("xpath=..");
  expect(Math.abs(waiting - (await above(reply)))).toBeLessThan(1);
  const replyLeft = (await reply.boundingBox())?.x ?? Number.NaN;
  expect(Math.abs(waitingLeft - replyLeft)).toBeLessThan(1);
});

test("the chat wears dotori's face and names the day above its first line", async () => {
  const page = await opened("light");
  await page.getByTestId("head").waitFor();
  expect(await page.getByTestId("day").count()).toBe(0);
  await say(page, "hello");
  expect(await page.getByTestId("day").allInnerTexts()).toEqual([
    wordsFor("ko").today,
  ]);
  await say(page, "again");
  expect(await page.getByTestId("day").count()).toBe(1);
});

async function asked(page: Page) {
  await page.getByTestId("composer").fill(SAMPLE_CARD_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("allow").waitFor();
}

test("a call that waits for the owner is allowed on its card", async () => {
  const page = await opened("light");
  await asked(page);
  const card = page.getByTestId("ask");
  expect(await read(card)).toContain("mina@example.com");
  expect(await page.getByTestId("thinking").count()).toBe(0);
  await page.getByTestId("allow").click();
  expect(await page.getByTestId("allow").count()).toBe(0);
  await page.getByTestId("ask-working").waitFor();
  await page.getByTestId("ask-working").waitFor({ state: "detached" });
  await saying(page, SAMPLE_SENT).waitFor();
  expect(await page.getByTestId("ask-ended").count()).toBe(0);
});

test("a channel's card shows after its words under the channel's name and is answered here", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_CHANNEL_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("allow").waitFor();
  expect(await page.getByTestId("origin").count()).toBe(1);
  expect(await read(page.getByTestId("origin"))).toContain(SAMPLE_CHANNEL.name);
  const words = await saying(page, SAMPLE_CHANNEL_TOLD).boundingBox();
  const card = await page.getByTestId("ask").boundingBox();
  expect((words?.y ?? 0) + (words?.height ?? 0)).toBeLessThanOrEqual(
    card?.y ?? 0,
  );
  expect(await page.getByTestId("to-waiting").count()).toBe(0);

  await say(page, Array.from({ length: 24 }, () => "hello").join("\n"));
  const toWaiting = page.getByTestId("to-waiting");
  await toWaiting.waitFor();
  await toWaiting.click();
  await toWaiting.waitFor({ state: "detached" });
  await page.getByTestId("allow").click();
  await page.getByTestId("allow").waitFor({ state: "detached" });
});

test("an allowed command shows what it printed on its card", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_SHELL_ASK);
  await page.getByTestId("send").click();
  expect(await page.getByTestId("came").count()).toBe(0);
  expect(await read(page.getByTestId("ask-pc"))).toContain("맥북");
  await page.getByTestId("allow").click();
  await saying(page, SAMPLE_SHELL_SAID).waitFor();
  expect(await read(page.getByTestId("ask-pc"))).toContain("맥북");
  expect(await read(page.getByTestId("came-output"))).toContain("244G");
  expect(await read(page.getByTestId("came"))).toContain("결과");
  expect(await page.getByTestId("long-open").count()).toBe(0);
});

test("a long command shows whole until it is answered, then its first rows", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_LONG_ASK);
  await page.getByTestId("send").click();
  const card = page.getByTestId("ask");
  await page.getByTestId("allow").waitFor();
  expect(await read(card)).toContain("이 작업을 실행할까요?");
  expect(await read(card)).toContain("count --sum");
  expect(await page.getByTestId("long-open").count()).toBe(0);

  await page.getByTestId("allow").click();
  await saying(page, SAMPLE_LONG_SAID).waitFor();
  expect(await read(card)).toContain("명령 실행");
  expect(await read(card)).not.toContain("이 작업을 실행할까요?");
  expect(await read(card)).not.toContain("count --sum");
  expect(await page.getByTestId("long-open").count()).toBe(2);
});

test("a long result opens whole on its own page and leaves the chat where it was", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_LONG_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("allow").click();
  await saying(page, SAMPLE_LONG_SAID).waitFor();
  const output = page.getByTestId("came-output");
  expect(await read(output)).toContain("walnut-0008");
  expect(await read(output)).not.toContain("walnut-0009");
  const button = output.getByTestId("long-open");
  await button.scrollIntoViewIfNeeded();
  const before = await output.boundingBox();

  await button.click();
  const list = page.getByTestId("long-list");
  await list.getByText("walnut-0009").waitFor();
  expect(await list.locator("*").count()).toBeLessThan(40);
  await list.hover();
  await page.mouse.wheel(0, 2000);
  await list.getByText("walnut-0121").waitFor();
  expect(await output.boundingBox()).toEqual(before);
  await page.getByTestId("long-close").click();
  await page.getByTestId("long-sheet").waitFor({ state: "detached" });
  expect(await output.boundingBox()).toEqual(before);
});

test("a declined call says so on its card and runs nothing", async () => {
  const page = await opened("light");
  await asked(page);
  await page.getByTestId("decline").click();
  const ended = page.getByTestId("ask-ended");
  await ended.waitFor();
  expect(await read(ended)).toBe(wordsFor("ko").declined);
  expect(await said(page)).toEqual([SAMPLE_CARD_ASK]);
});

test("a failed answer says why, shows the details, and tries again", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_FAILURE_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("retry").waitFor();
  expect(await read(page.getByTestId("failed"))).toContain(
    wordsFor("ko").failedBusy,
  );
  expect(await page.getByTestId("failed-detail").count()).toBe(0);
  await page.getByTestId("failed-details").click();
  expect(await page.getByTestId("failed-detail").innerText()).toBe(
    SAMPLE_FAILURE_DETAIL,
  );
  await page.getByTestId("retry").click();
  await saying(page, SAMPLE_RETRIED).waitFor();
  expect(await page.getByTestId("failed").count()).toBe(0);
  expect(await page.getByTestId("failed-line").count()).toBe(1);
});

const DOT = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
  "base64",
);

async function chose(page: Page, from: string, name: string, kind: string) {
  await page.getByTestId("attach").click();
  const choosing = page.waitForEvent("filechooser");
  await page.getByTestId(from).click();
  await (await choosing).setFiles({ name, mimeType: kind, buffer: DOT });
  await page.getByTestId("draft").filter({ hasText: name }).waitFor();
}

test("a photo and a file picked on the phone go with the words", async () => {
  const page = await opened("light");
  await chose(page, "pick-photos", "dot.png", "image/png");
  await chose(page, "pick-files", "plan.pdf", "application/pdf");
  expect(await page.getByTestId("pick-tray").count()).toBe(0);
  await page.getByTestId("composer").fill("이거 봐 줘");
  await page.getByTestId("send").click();
  await saying(page, SAMPLE_GOT).waitFor();
  expect(await page.getByTestId("draft").count()).toBe(0);
  expect(
    await page.getByTestId("sent-picture").getAttribute("aria-label"),
  ).toBe("dot.png");
  expect(await read(page.getByTestId("sent-file"))).toContain("plan.pdf");
});

test("a picture opens over the chat before and after it is sent, and closes again", async () => {
  const page = await opened("light");
  await chose(page, "pick-photos", "dot.png", "image/png");
  await page.getByTestId("draft-picture").click();
  expect(await page.getByTestId("picture").getAttribute("aria-label")).toBe(
    "dot.png",
  );
  await page.getByTestId("picture-close").click();
  expect(await page.getByTestId("picture-view").count()).toBe(0);
  expect(await page.getByTestId("draft").count()).toBe(1);
  await page.getByTestId("send").click();
  await page.getByTestId("sent-picture").click();
  await page.getByTestId("picture").waitFor();
  await page.getByTestId("picture-close").click();
  expect(await page.getByTestId("picture-view").count()).toBe(0);
});

test("a picture the assistant sends shows at once and opens, and a file beside it can be saved and shared", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_FILES_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("sent-picture").click();
  expect(await page.getByTestId("picture").getAttribute("aria-label")).toBe(
    SAMPLE_FILES[0] ?? "",
  );
  expect(await page.getByTestId("picture-save").count()).toBe(1);
  expect(await page.getByTestId("picture-share").count()).toBe(1);
  await page.getByTestId("picture-close").click();
  expect(await read(page.getByTestId("sent-file"))).toContain(
    SAMPLE_FILES[1] ?? "",
  );
  expect(await page.getByTestId("sent-save").count()).toBe(1);
  expect(await page.getByTestId("sent-share").count()).toBe(1);
});

test("pictures the assistant sends together stand in even squares, with other files under them", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_PICTURES_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("sent-picture").nth(2).waitFor();
  const boxes = await Promise.all(
    [0, 1, 2].map((n) => page.getByTestId("sent-picture").nth(n).boundingBox()),
  );
  const [first, second, third] = boxes;
  expect(first?.width).toBe(first?.height);
  expect(second?.width).toBe(first?.width);
  expect(third?.width).toBe(first?.width);
  expect(second?.y).toBe(first?.y);
  const file = await page.getByTestId("sent-file").boundingBox();
  expect(file?.y).toBeGreaterThanOrEqual(
    (third?.y ?? 0) + (third?.height ?? 0),
  );
});

test("a picked file can be taken off before sending", async () => {
  const page = await opened("light");
  await chose(page, "pick-files", "plan.pdf", "application/pdf");
  await page.getByTestId("take-off").click();
  expect(await page.getByTestId("draft").count()).toBe(0);
  expect(await page.getByTestId("send").isDisabled()).toBe(true);
});

test("a card asking for a token takes it on the phone and says it was kept", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_FORM_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("form-value").waitFor();
  expect(await page.getByTestId("form-value").getAttribute("type")).toBe(
    "password",
  );
  await page.getByTestId("form-value").fill("hunter2");
  await page.getByTestId("form-keep").click();
  const came = page.getByTestId("form-came");
  await came.waitFor();
  expect(await read(came)).toContain(SAMPLE_FORM_KEPT);
  expect(await page.getByText("hunter2").count()).toBe(0);
});

async function heardElsewhere(page: Page) {
  await page.getByTestId("composer").fill(SAMPLE_TRAFFIC_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("also-sent").waitFor();
}

test("holding what a routine or another app said opens the same menu a reply has", async () => {
  const page = await opened("light");
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await heardElsewhere(page);
  await hold(page, (await said(page)).indexOf(SAMPLE_ROUTINE_TOLD));
  await page.getByTestId("menu-copy").click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    SAMPLE_ROUTINE_TOLD,
  );
  await hold(page, (await said(page)).indexOf(SAMPLE_TRAFFIC_ASKED));
  await page.getByTestId("menu-reply").click();
  expect(await read(page.getByTestId("replying"))).toContain(
    SAMPLE_TRAFFIC_ASKED,
  );
});

test("pulling what another app or channel said answers it here", async () => {
  const page = await opened("light");
  await heardElsewhere(page);
  await swipe(page, (await said(page)).indexOf(SAMPLE_TRAFFIC_TOLD));
  expect(await read(page.getByTestId("replying"))).toContain(
    SAMPLE_TRAFFIC_TOLD,
  );
  await page.getByTestId("reply-off").click();
  await page.getByTestId("composer").fill(SAMPLE_CHANNEL_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("allow").waitFor();
  await swipe(page, (await said(page)).indexOf(SAMPLE_CHANNEL_TOLD));
  expect(await read(page.getByTestId("replying"))).toContain(
    SAMPLE_CHANNEL_TOLD,
  );
});

test("pulling what a routine said answers it, and the quote leads back to it", async () => {
  const page = await opened("dark");
  await heardElsewhere(page);
  await swipe(page, (await said(page)).indexOf(SAMPLE_ROUTINE_TOLD));
  await say(page, "고마워");
  const answer = saying(page, "고마워");
  expect(await read(answer.getByTestId("quote"))).toContain(
    SAMPLE_ROUTINE_TOLD,
  );
  await answer.getByTestId("quote").click();
  await page
    .getByTestId("line")
    .filter({ has: page.getByTestId("also-sent") })
    .getByTestId("sought")
    .waitFor();
});

test("lines from Slack and routines show where they were said", async () => {
  const page = await opened("light");
  await page.getByTestId("composer").fill(SAMPLE_TRAFFIC_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("also-sent").waitFor();
  const heads = await page.getByTestId("origin").allInnerTexts();
  expect(heads).toHaveLength(3);
  const ko = wordsFor("ko");
  const name = `Slack ${SAMPLE_ROOM_NAME}`;
  expect(heads[0]).toContain(filled(ko.sentFrom, { name }));
  expect(heads[1]).toContain(filled(ko.sentTo, { name }));
  expect(heads[2]).toContain(SAMPLE_ROUTINE);
  expect(heads[2]).toContain(filled(ko.alsoSent, { name: "Telegram" }));
});

test("a handed job shows how it goes, and its sheet shows the steps and the brief", async () => {
  const page = await opened("light");
  const ko = wordsFor("ko");
  await page.getByTestId("composer").fill(SAMPLE_JOB_ASK);
  await page.getByTestId("send").click();
  const card = page.getByTestId("job");
  await card.waitFor();
  expect(await read(card)).toContain(SAMPLE_JOB_TITLE);
  await page
    .getByText(drawnAs(SAMPLE_JOB_STEPS[0] ?? ""), { exact: false })
    .waitFor();
  expect(await read(page.getByTestId("job-said"))).toMatch(/\(0:0\d\)$/);
  await card.click();
  expect(await read(card.getByTestId("job-pc"))).toContain(SAMPLE_JOB_RAN.pc);
  const sheet = page.getByTestId("job-sheet");
  await sheet.waitFor();
  expect(await read(page.getByTestId("job-brief"))).toContain(SAMPLE_JOB_BRIEF);
  expect(await read(sheet)).toContain(ko.jobHanded);
  expect(await read(page.getByTestId("job-agent"))).toContain(
    `${SAMPLE_JOB_RAN.provider} (${SAMPLE_JOB_RAN.model})`,
  );
  expect(
    await page.getByTestId("job-sheet-list").getByTestId("job-close").count(),
  ).toBe(0);
  await page.getByTestId("job-close").click();
  expect(await sheet.count()).toBe(1);
  await sheet.waitFor({ state: "detached" });
  await page
    .getByTestId("job-said")
    .filter({ hasText: drawnAs(ko.jobFinished) })
    .waitFor({ timeout: 10_000 });
  expect((await said(page)).join("\n")).toContain(SAMPLE_JOB_BACK);
}, 15_000);

test("a job ended by a usage limit says when it lifts on its card and in its sheet", async () => {
  const page = await opened("light");
  const ko = wordsFor("ko");
  await page.getByTestId("composer").fill(SAMPLE_JOB_LIMIT_ASK);
  await page.getByTestId("send").click();
  const card = page.getByTestId("job-said");
  await card
    .filter({ hasText: drawnAs(ko.jobLimited) })
    .waitFor({ timeout: 10_000 });
  expect(await read(card)).toMatch(/\d:\d\d에 풀려요\./);
  await page.getByTestId("job").click();
  await page.getByTestId("job-sheet").waitFor();
  expect(await read(page.getByTestId("job-step-ended"))).toMatch(
    /\d:\d\d에 풀려요\./,
  );
}, 15_000);

test("stopping a running job from its card ends it as stopped without opening the sheet", async () => {
  const page = await opened("light");
  const ko = wordsFor("ko");
  await page.getByTestId("composer").fill(SAMPLE_JOB_ASK);
  await page.getByTestId("send").click();
  const stop = page.getByTestId("job-stop");
  await stop.waitFor();
  expect(await stop.getAttribute("aria-label")).toBe(ko.jobStop);
  const card = page.getByTestId("job-card");
  const height = async () => (await card.boundingBox())?.height;
  const running = await height();
  await page.getByText(drawnAs(SAMPLE_JOB_STEPS[0] ?? "")).waitFor();
  expect(await height()).toBe(running);
  await stop.click();
  expect(await page.getByTestId("job-sheet").count()).toBe(0);
  await page
    .getByTestId("job-said")
    .filter({ hasText: drawnAs(ko.jobStopped) })
    .waitFor({ timeout: 10_000 });
  expect(await page.getByTestId("job-stop").count()).toBe(0);
  expect(await height()).toBe(running);
}, 15_000);

test("stopping a running job from its sheet keeps the sheet open and updates it to stopped", async () => {
  const page = await opened("light");
  const ko = wordsFor("ko");
  await page.getByTestId("composer").fill(SAMPLE_JOB_ASK);
  await page.getByTestId("send").click();
  await page.getByTestId("job").click();
  const sheet = page.getByTestId("job-sheet");
  await sheet.waitFor();
  const stop = page.getByTestId("job-sheet-stop");
  await stop.waitFor();
  await stop.click();
  await page
    .getByTestId("job-sheet-said")
    .filter({ hasText: drawnAs(ko.jobStopped) })
    .waitFor({ timeout: 10_000 });
  expect(await sheet.count()).toBe(1);
  expect(await page.getByTestId("job-sheet-stop").count()).toBe(0);
  expect(await read(page.getByTestId("job-step-ended"))).toContain(
    ko.jobStopped,
  );
}, 15_000);

async function browserAsks(page: Page, text: string, card: string) {
  await page.getByTestId("composer").fill(text);
  await page.getByTestId("send").click();
  await page.getByTestId(card).waitFor();
}

test("a login form the browser shows is filled on the phone", async () => {
  const page = await opened("light");
  await browserAsks(page, SAMPLE_FILL_ASK, "fill-card");
  expect(await page.getByTestId("card-field-4").getAttribute("type")).toBe(
    "password",
  );
  await page.getByTestId("card-field-3").fill("mina");
  await page.getByTestId("card-field-4").fill("hunter2");
  await page.getByTestId("card-check-5").click();
  expect(
    await page.getByTestId("card-check-5").getAttribute("aria-checked"),
  ).toBe("true");
  await page.getByTestId("card-submit").click();
  await saying(page, SAMPLE_FILLED).waitFor();
  expect(await page.getByTestId("fill-card").count()).toBe(0);
  expect(await page.getByText("hunter2").count()).toBe(0);
});

test("a kept account logs in once the owner picks it and allows", async () => {
  const page = await opened("light");
  await browserAsks(page, SAMPLE_KEPT_ASK, "kept-login");
  await page.getByTestId("card-account-1").click();
  expect(
    await page.getByTestId("card-account-1").getAttribute("aria-checked"),
  ).toBe("true");
  await page.getByTestId("card-allow").click();
  await saying(page, SAMPLE_BROWSER_DONE).waitFor();
  expect(await page.getByTestId("kept-login").count()).toBe(0);
});

test("a site's own login can be put off", async () => {
  const page = await opened("light");
  await browserAsks(page, SAMPLE_SITE_LOGIN_ASK, "site-login");
  expect(await page.getByTestId("login-secret").getAttribute("type")).toBe(
    "password",
  );
  await page.getByTestId("login-cancel").click();
  await saying(page, SAMPLE_BROWSER_DONE).waitFor();
  expect(await page.getByTestId("site-login").count()).toBe(0);
});

test("what dotori asks on a page shows the page as it is now, and a message puts it off", async () => {
  const page = await opened("light");
  await browserAsks(page, SAMPLE_PAGE_ASK, "page-card");
  const picture = page.locator('[data-testid="page-preview"] img');
  await picture.waitFor({ state: "attached" });
  expect(await picture.getAttribute("src")).toStartWith("data:image/");
  expect(await page.getByTestId("page-open").count()).toBe(1);
  await page.getByTestId("composer").fill("later");
  await page.getByTestId("send").click();
  await saying(page, SAMPLE_BROWSER_DONE).waitFor();
  expect(await page.getByTestId("page-card").count()).toBe(0);
});

async function shot(page: Page): Promise<string> {
  const picture = page.locator('[data-testid="browser-shot"] img');
  if ((await picture.count()) === 0) {
    return "";
  }
  return decodeURIComponent((await picture.getAttribute("src")) ?? "");
}

async function pageShows(page: Page, part: string) {
  expect(await soon(async () => (await shot(page)).includes(part))).toBe(true);
}

async function touched(page: Page, x: number, y: number) {
  const shown = await page
    .locator('[data-testid="browser-shot"] img')
    .boundingBox();
  const scale = (shown?.width ?? 0) / SAMPLE_HELD.width;
  await page.mouse.click(
    (shown?.x ?? 0) + x * scale,
    (shown?.y ?? 0) + y * scale,
  );
}

test("the phone takes the page over, and a tap, typing, a picker and a dialog reach the page", async () => {
  const page = await opened("light");
  await browserAsks(page, SAMPLE_PAGE_ASK, "page-card");
  await page.getByTestId("page-open").click();
  await page.getByTestId("browser-screen").waitFor();
  await pageShows(page, `width="${SAMPLE_HELD.width}"`);
  await touched(page, SAMPLE_HELD.left + 30, 168);
  await pageShows(page, 'class="ticked"');
  await touched(page, SAMPLE_HELD.left + 40, 246);
  await page.getByTestId("browser-keyboard").click();
  expect(
    await page.getByTestId("browser-keyboard").getAttribute("aria-pressed"),
  ).toBe("true");
  await page.keyboard.type("minaa");
  await page.keyboard.press("Backspace");
  await pageShows(page, ">mina<");
  await touched(page, SAMPLE_HELD.left + 40, 322);
  await page.getByTestId("browser-picker").waitFor();
  await page.getByTestId("picker-option-1").click();
  await pageShows(page, ">부산<");
  expect(await page.getByTestId("browser-picker").count()).toBe(0);
  await touched(page, SAMPLE_HELD.left + 40, 400);
  await page.getByTestId("picker-message").waitFor();
  expect(await read(page.getByTestId("picker-message"))).toBe(SAMPLE_CONFIRM);
  await page.getByTestId("picker-put").click();
  await pageShows(page, ">Sent<");
});

test("the browser's menu turns on the trackpad pointer, its help opens and closes, and done gives the page back", async () => {
  const page = await opened("light");
  await browserAsks(page, SAMPLE_PAGE_ASK, "page-card");
  await page.getByTestId("page-open").click();
  await pageShows(page, `width="${SAMPLE_HELD.width}"`);
  await page.getByTestId("browser-more").click();
  await page.getByTestId("browser-trackpad").click();
  expect(await page.getByTestId("browser-pointer").count()).toBe(1);
  await page.getByTestId("browser-how-to").click();
  await page.getByTestId("browser-how-to-sheet").waitFor();
  await page.getByTestId("browser-how-to-close").click();
  await page.getByTestId("browser-how-to-sheet").waitFor({ state: "detached" });
  await page.getByTestId("browser-done").click();
  await saying(page, SAMPLE_BROWSER_DONE).waitFor();
  expect(await page.getByTestId("page-card").count()).toBe(0);
});

async function openedRoutines() {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-routines").click();
  await page.getByTestId("routines").waitFor();
  await page.getByTestId("routine").nth(2).waitFor();
  return page;
}

async function pullRoutine(page: Page, share: number) {
  const box = await page.getByTestId("routine").first().boundingBox();
  if (box === null) {
    throw new Error("the routine is not drawn");
  }
  const y = box.y + box.height / 2;
  const x = box.x + box.width * 0.8;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - box.width * share, y, { steps: 12 });
  await page.mouse.up();
}

test("the menu opens the routines page, where a routine turns off, and a pull short of half the row does nothing", async () => {
  const page = await openedRoutines();
  const [first] = SAMPLE_ROUTINES.routines;
  const toggle = page.getByTestId("routine-switch").first();
  expect(await toggle.getAttribute("aria-checked")).toBe("true");
  await toggle.click();
  expect(await toggle.getAttribute("aria-checked")).toBe("false");
  expect(await read(page.getByTestId("routine").first())).toContain(
    first?.name ?? "?",
  );
  expect(await read(page.getByTestId("routine").first())).toContain(
    first?.about ?? "?",
  );
  expect(await page.getByTestId("routine-about").count()).toBe(2);
  await pullRoutine(page, 0.4);
  await Bun.sleep(300);
  expect(await page.getByTestId("routine").count()).toBe(3);
  expect(await page.getByTestId("routine-remove-ask").count()).toBe(0);
  await page.getByTestId("back").click();
  await page.getByTestId("composer").waitFor();
});

test("a pull past half a routine's row asks by its name, and a no keeps it", async () => {
  const page = await openedRoutines();
  const [first] = SAMPLE_ROUTINES.routines;
  await pullRoutine(page, 0.7);
  expect(await read(page.getByTestId("routine-remove-ask"))).toContain(
    first?.name ?? "?",
  );
  await page.getByTestId("routine-remove-no").click();
  await page.getByTestId("routine-remove-ask").waitFor({ state: "detached" });
  expect(await page.getByTestId("routine").count()).toBe(3);
});

test("a routine pulled past half its row is removed on a yes", async () => {
  const page = await openedRoutines();
  const [, second] = SAMPLE_ROUTINES.routines;
  await pullRoutine(page, 0.7);
  await page.getByTestId("routine-remove-yes").click();
  await page.getByTestId("routine").nth(2).waitFor({ state: "detached" });
  expect(await read(page.getByTestId("routine").first())).toContain(
    second?.name ?? "?",
  );
});

test("a skill stays when the ask to remove it is turned down", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-skills").click();
  const [first] = SAMPLE_SKILLS.skills;
  await page.getByTestId(`skill-${first?.id ?? "?"}`).click();
  await page.getByTestId("skill-remove").click();
  await page.getByTestId("skill-remove-no").click();
  await page.getByTestId("skill-remove-ask").waitFor({ state: "detached" });
  expect(await read(page.getByTestId("skill-body"))).toContain("PDF");
});

test("the menu opens the skills, where a skill reads and is removed once asked", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-skills").click();
  await page.getByTestId("skills").waitFor();
  const [first, second] = SAMPLE_SKILLS.skills;
  const row = page.getByTestId(`skill-${first?.id ?? "?"}`);
  await row.getByTestId("site-mark-picture").waitFor();
  await row.click();
  await page.getByTestId("skill-body").waitFor();
  await page
    .getByTestId("skill-site")
    .getByTestId("site-mark-picture")
    .waitFor();
  expect(await read(page.getByTestId("skill-body"))).toContain("PDF");
  expect(await page.getByTestId("skill-file-text").count()).toBe(0);
  await page.getByTestId("skill-file").click();
  expect(await read(page.getByTestId("skill-file-text"))).toContain(
    SAMPLE_SKILL.files[0]?.text ?? "?",
  );
  await page.getByTestId("skill-remove").click();
  await page.getByTestId("skill-remove-yes").click();
  await page.getByTestId("skills").waitFor();
  await page
    .getByTestId(`skill-${first?.id ?? "?"}`)
    .waitFor({ state: "detached" });
  expect(await page.getByTestId(`skill-${second?.id ?? "?"}`).count()).toBe(1);
});

for (const place of ["skills", "routines"]) {
  test(`a long list of ${place} scrolls down to its last row`, async () => {
    if (web === null) {
      throw new Error("the web build did not start");
    }
    const page = await web.open("/?more=30", { scheme: "light", scale: 1 });
    await page.getByTestId("menu").click();
    await page.getByTestId(`place-${place}`).click();
    await page.getByTestId(place).waitFor();
    const last = page.getByText("more-30", { exact: true });
    await page.mouse.move(PHONE.width / 2, PHONE.height / 2);
    for (let turns = 0; turns < 40; turns += 1) {
      await page.mouse.wheel(0, WHEEL);
    }
    expect(await soon(() => inView(page, last))).toBe(true);
  });
}

test("the menu opens the memory, where a search narrows it", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-memory").click();
  await page.getByTestId("memory").waitFor();
  await page.getByTestId("memory-part-recent").waitFor();
  await page.getByTestId("memory-search").fill("판교");
  await page.getByTestId("fact-f3").waitFor();
  expect(await page.getByTestId("memory-part-recent").count()).toBe(0);
  expect(await page.getByTestId("fact-f5").count()).toBe(0);
  await page.getByTestId("memory-search-clear").click();
  await page.getByTestId("memory-part-recent").waitFor();
});

test("a part of the memory lists its facts under what they are about", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-memory").click();
  await page.getByTestId("memory-part-work").click();
  await page
    .getByTestId("memory-section-e1")
    .getByText("회사")
    .first()
    .waitFor();
  await page.getByTestId("fact-f3").waitFor();
});

test("a fact erased from a part of the memory leaves the part", async () => {
  const page = await opened("light");
  await page.goto(new URL("/memory-part?id=work", page.url()).href);
  await page.getByTestId("fact-f3").click();
  await page.getByTestId("fact-forget").click();
  await page.getByTestId("fact-forget-yes").click();
  await page.getByTestId("fact-page").waitFor({ state: "detached" });
  await page.getByTestId("fact-f3").waitFor({ state: "detached" });
  await page.getByTestId("fact-f0").waitFor();
});

test("a fact shows the words it rests on and leads to the one it replaced", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-memory").click();
  await page.getByTestId("memory-search").fill("판교");
  await page.getByTestId("fact-f3").click();
  const moved = SAMPLE_FACTS.get("f3");
  await page.getByTestId("fact-heard").first().waitFor();
  expect(await read(page.getByTestId("fact-text"))).toBe(moved?.text ?? "?");
  expect(await page.getByTestId("fact-heard").count()).toBe(
    moved?.heard.length ?? 0,
  );
  await page.getByTestId("fact-around-f0").click();
  await page.getByTestId("fact-around-f3").waitFor();
  expect(await read(page.getByTestId("fact-text").last())).toBe(
    SAMPLE_FACTS.get("f0")?.text ?? "?",
  );
});

test("a fact is erased once asked", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-memory").click();
  await page.getByTestId("memory-search").fill("판교");
  await page.getByTestId("fact-f3").click();
  await page.getByTestId("fact-forget").click();
  await page.getByTestId("fact-forget-yes").click();
  await page.getByTestId("fact-page").waitFor({ state: "detached" });
  await page.getByTestId("fact-f3").waitFor({ state: "detached" });
  expect(await read(page.getByTestId("memory-missed"))).toBe(
    SAMPLE_NO_MATCH.title,
  );
});

test("a fact tidying merged into another splits back off and is listed again", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-memory").click();
  await page.getByTestId("memory-search").fill("판교");
  await page.getByTestId("fact-f3").click();
  await page.getByTestId("fact-undo-f6").click();
  await page.getByTestId("fact-undo-f6").waitFor({ state: "detached" });
  await page.getByTestId("fact-around-f0").waitFor();
  await page.getByTestId("back").filter({ visible: true }).click();
  await page.getByTestId("memory-search").fill("판교 사무실");
  await page.getByTestId("fact-f6").waitFor();
});

test("the settings rename the assistant, pick a language and stop a name at its length", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  const name = page.getByTestId("setting-assistant");
  await name.waitFor();
  expect(await name.inputValue()).toBe(SAMPLE_SETTINGS["assistant"] ?? "?");
  await name.fill("밤톨");
  await name.press("Enter");
  await page.getByTestId("setting-language").click();
  expect(await page.getByTestId("choice-ko").getAttribute("aria-checked")).toBe(
    "true",
  );
  await page.getByTestId("choice-en").click();
  await page.getByTestId("choice-sheet").waitFor({ state: "detached" });
  await page.getByTestId("setting-language").getByText("English").waitFor();
  await page.getByTestId("back").filter({ visible: true }).click();
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  expect(await page.getByTestId("setting-assistant").inputValue()).toBe("밤톨");
});

test("the instructions are written on many lines, kept, and their first line shows in the settings", async () => {
  const page = await opened("dark");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-instructions").click();
  const told = page.getByTestId("setting-instructions");
  await told.fill("존댓말로 말해 줘\n밤에는 짧게");
  await told.blur();
  await page.getByTestId("back").filter({ visible: true }).click();
  await page
    .getByTestId("settings-instructions")
    .getByText("존댓말로 말해 줘", { exact: true })
    .waitFor();
  await page.getByTestId("settings-instructions").click();
  expect(await page.getByTestId("setting-instructions").inputValue()).toBe(
    "존댓말로 말해 줘\n밤에는 짧게",
  );
});

test("the model part takes a new key without showing the one kept, and the settings name the model chosen", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-model").click();
  const key = page.getByTestId("setting-api_key");
  await key.waitFor();
  expect(await key.inputValue()).toBe("");
  expect(await key.getAttribute("placeholder")).toBe(wordsFor("ko").secretKept);
  await key.fill("sk-new");
  await key.press("Enter");
  expect(await key.inputValue()).toBe("");
  await page.getByTestId("setting-chat_model").click();
  await page.getByTestId("choice-claude-opus-5-5").click();
  await page.getByTestId("choice-sheet").waitFor({ state: "detached" });
  await page.getByTestId("back").filter({ visible: true }).click();
  await page
    .getByTestId("settings-model")
    .getByText("Claude Opus 5.5", { exact: true })
    .waitFor();
});

test("a connector asks as chosen in a sheet", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-connectors").waitFor();
  await page.getByTestId("settings-connectors").click();
  await page.getByTestId("connectors").waitFor();
  expect(
    await page
      .getByTestId("connectors")
      .getByTestId("setting-telegram")
      .count(),
  ).toBe(0);
  await page.getByTestId("connector-item-mcp:notion").click();
  await page.getByTestId("connector-item-page").waitFor();
  const asks = page.getByTestId("connector-ask-row");
  await asks.getByText("자동 판단", { exact: true }).waitFor();
  await asks.click();
  await page
    .getByTestId("connector-ask-sheet")
    .getByText(wordsFor("ko").connectorAsk, { exact: true })
    .waitFor();
  expect(
    await page.getByTestId("connector-ask-auto").getAttribute("aria-checked"),
  ).toBe("true");
  await page.getByTestId("connector-ask-changes").click();
  await page.getByTestId("connector-ask-sheet").waitFor({ state: "detached" });
  await asks.getByText("데이터 변경", { exact: true }).waitFor();
  await page.getByTestId("connector-save").click();
  await page.getByTestId("connectors-rows").waitFor();
}, 15_000);

test("the menu opens the settings, where the usage counts over the span chosen", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings").waitFor();
  expect(await read(page.getByTestId("settings-usage"))).not.toContain(
    SAMPLE_USAGE.total,
  );
  await page.getByTestId("settings-usage").click();
  await page.getByTestId("usage-totals").waitFor();
  await page.getByTestId("usage-span-week").click();
  await page.getByTestId("usage-totals").waitFor();
  expect(await read(page.getByTestId("usage-totals"))).toContain(
    SAMPLE_USAGE.total,
  );
  expect(await read(page.getByTestId("usage-models"))).toContain(
    SAMPLE_USAGE.models.rows[1]?.name ?? "?",
  );
});

test("a PC that has used no tokens says so on the usage page", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?bare=1", { scheme: "light", scale: 1 });
  await page.getByTestId("menu").click();
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings-usage").click();
  await page.getByTestId("usage-empty").waitFor();
});

for (const width of [375, 180]) {
  test(`at ${String(width)} points wide every usage row stays on one line with a whole count and truncated long names`, async () => {
    const page = await opened("light");
    await page.setViewportSize({ width, height: 852 });
    await page.getByTestId("menu").click();
    await page.getByTestId("place-settings").click();
    await page.getByTestId("settings-usage").click();
    await page.getByTestId("usage-totals").waitFor();
    const counts = await page.getByTestId("usage-count").evaluateAll((all) =>
      all.map((count) => {
        const drawn = count.getBoundingClientRect();
        const label = count.previousElementSibling;
        const name = label?.getBoundingClientRect();
        const lines =
          drawn.height / Number.parseFloat(getComputedStyle(count).lineHeight);
        const nameLines =
          label === null || name === undefined
            ? 0
            : name.height /
              Number.parseFloat(getComputedStyle(label).lineHeight);
        const beside =
          name !== undefined &&
          drawn.left >= name.right &&
          Math.abs(drawn.top - name.top) < 2;
        const whole = count.scrollWidth <= count.clientWidth;
        const ellipsized =
          label !== null &&
          getComputedStyle(label).textOverflow === "ellipsis" &&
          label.scrollWidth > label.clientWidth;
        return {
          name: label?.textContent ?? "",
          text: count.textContent,
          lines,
          nameLines,
          beside,
          whole,
          ellipsized,
        };
      }),
    );
    expect(counts.length).toBe(
      SAMPLE_USAGE.models.rows.length + SAMPLE_USAGE.works.rows.length,
    );
    const total = await page
      .getByTestId("usage-total")
      .evaluate((drawn) => drawn.scrollWidth <= drawn.clientWidth);
    expect(total).toBe(true);
    for (const count of counts) {
      expect({
        text: count.text,
        lines: count.lines,
        nameLines: count.nameLines,
        beside: count.beside,
        whole: count.whole,
      }).toEqual({
        text: count.text,
        lines: 1,
        nameLines: 1,
        beside: true,
        whole: true,
      });
    }
    const longModel = counts.find(
      (count) => count.name === "deepseek/deepseek-v4.1-flash-santa",
    );
    expect(longModel?.ellipsized).toBe(true);
  });
}

test("the menu button slides the places in from the left, and a press beside them closes them", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  for (const place of ["routines", "memory", "skills", "settings"]) {
    await page.getByTestId(`place-${place}`).waitFor();
  }
  const panel = await settledBox(page.getByTestId("places"));
  expect(panel.x).toBe(0);
  expect(panel.y).toBe(0);
  expect(panel.height).toBe(PHONE.height);
  expect(panel.width).toBeLessThan(PHONE.width);
  await page
    .getByTestId("places-away")
    .click({ position: { x: PHONE.width - 20, y: 700 } });
  await page.getByTestId("places").waitFor({ state: "detached" });
  const shut = await settledBox(page.getByTestId("places-shut"));
  expect(shut.x + shut.width).toBeLessThanOrEqual(0);
});

async function drawnColor(page: Page, x: number, y: number) {
  const png = await page.screenshot({ clip: { x, y, width: 1, height: 1 } });
  return await page.evaluate(
    async (bytes) => {
      const picture = await createImageBitmap(
        new Blob([new Uint8Array(bytes)]),
      );
      const pen = new OffscreenCanvas(1, 1).getContext("2d");
      pen?.drawImage(picture, 0, 0);
      return [...(pen?.getImageData(0, 0, 1, 1).data ?? [])].slice(0, 3);
    },
    [...png],
  );
}

function partsOf(color: string): number[] {
  return [1, 3, 5].map((at) => Number.parseInt(color.slice(at, at + 2), 16));
}

for (const scheme of ["light", "dark"] as const) {
  test(`what floats over the ${scheme} chat is painted in the theme's surface`, async () => {
    const page = await opened(scheme);
    const surface = partsOf(tokens.colors.acorn[scheme].surface);
    for (const id of ["menu", "plate", "composer"]) {
      const { x, y, width } = await settledBox(page.getByTestId(id));
      expect(await drawnColor(page, x + width / 2, y + 4)).toEqual(surface);
    }
  });
}

test("the chat keeps its colors under the shut places, before and after they open", async () => {
  const page = await opened("light");
  await say(page, "hi");
  const bubble = page.getByTestId("said").first().locator("..");
  const { x, y, width } = await settledBox(bubble);
  const color = () => drawnColor(page, x + width / 2, y + 4);
  const owner = partsOf(tokens.colors.acorn.light.owner);
  expect(await color()).toEqual(owner);
  await page.getByTestId("menu").click();
  await page.getByTestId("places").waitFor();
  await page
    .getByTestId("places-away")
    .click({ position: { x: PHONE.width - 20, y: 700 } });
  await page.getByTestId("places").waitFor({ state: "detached" });
  await settledBox(page.getByTestId("places-shut"));
  expect(await soon(async () => String(await color()) === String(owner))).toBe(
    true,
  );
});

test("the places are drawn once, shut or open", async () => {
  const page = await opened("dark");
  const settings = page.getByTestId("place-settings");
  const before = await settings.elementHandle();
  await page.getByTestId("menu").click();
  await page.getByTestId("places").waitFor();
  expect(await settings.count()).toBe(1);
  expect(
    await settings.evaluate((now, was) => now.isSameNode(was), before),
  ).toBe(true);
});

test("a swipe to the right brings the places with the finger, and a swipe back sends them away", async () => {
  const page = await opened("light");
  await say(page, "hello");
  const middle = { x: PHONE.width / 2, y: PHONE.height / 2 };
  await slide(page, { x: 30, y: middle.y }, 120, true);
  const dragged = await page.getByTestId("places-shut").boundingBox();
  expect(dragged).not.toBeNull();
  expect((dragged?.x ?? 0) + (dragged?.width ?? 0)).toBeGreaterThan(60);
  expect(dragged?.x ?? 0).toBeLessThan(0);
  await page.mouse.move(250, middle.y, { steps: 6 });
  await page.mouse.up();
  await page.getByTestId("places").waitFor();
  expect((await settledBox(page.getByTestId("places"))).x).toBe(0);
  await slide(page, middle, -200);
  await page.getByTestId("places").waitFor({ state: "detached" });
});

test("a short swipe to the right leaves the places shut, and a swipe to the left still answers a line", async () => {
  const page = await opened("light");
  await say(page, "hello");
  await slide(page, { x: 100, y: PHONE.height / 2 }, 50);
  const shut = await settledBox(page.getByTestId("places-shut"));
  expect(shut.x + shut.width).toBeLessThanOrEqual(0);
  expect(await page.getByTestId("places").count()).toBe(0);
  await swipe(page, 0);
  await page.getByTestId("replying").waitFor();
  expect(await page.getByTestId("places").count()).toBe(0);
});

test("a drag across the composer moves no panel", async () => {
  const page = await opened("light");
  await say(page, "hello");
  await page.getByTestId("composer").fill("some words to drag across");
  const box = await page.getByTestId("composer").boundingBox();
  expect(box).not.toBeNull();
  await slide(
    page,
    { x: (box?.x ?? 0) + 10, y: (box?.y ?? 0) + (box?.height ?? 0) / 2 },
    220,
  );
  const shut = await settledBox(page.getByTestId("places-shut"));
  expect(shut.x + shut.width).toBeLessThanOrEqual(0);
  expect(await page.getByTestId("places").count()).toBe(0);
});

test("a sample asked for with the places open starts with them open, and they close like any other", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?places=1", { scheme: "light", scale: 1 });
  await page.getByTestId("places").waitFor();
  expect((await settledBox(page.getByTestId("places"))).x).toBe(0);
  await page
    .getByTestId("places-away")
    .click({ position: { x: PHONE.width - 20, y: 700 } });
  await page.getByTestId("places").waitFor({ state: "detached" });
  await page.getByTestId("menu").click();
  await page.getByTestId("places").waitFor();
});

test("the open places list routines, memory, and skills without glimpses and navigate to each page", async () => {
  const page = await opened("light");
  for (const place of ["routines", "memory", "skills"]) {
    await page.getByTestId("menu").click();
    await page.getByTestId("places").waitFor();
    await settledBox(page.getByTestId("places"));
    for (const name of ["routines", "memory", "skills"]) {
      await page.getByTestId(`place-${name}`).waitFor();
      expect(await page.getByTestId(`glimpse-${name}`).count()).toBe(0);
    }
    await page.getByTestId(`place-${place}`).click();
    await page.getByTestId(place).waitFor();
    expect(await page.getByTestId("places").count()).toBe(0);
    await page.getByTestId("back").click();
    await page.getByTestId("composer").waitFor();
  }
}, 15_000);

test("the places list does not scroll even after adding channels", async () => {
  const page = await opened("light");
  for (const name of ["여행", "업무", "쇼핑"]) {
    await page.getByTestId("menu").click();
    await page.getByTestId("places").waitFor();
    await settledBox(page.getByTestId("places"));
    await page.getByTestId("topic-add").click();
    await page.getByTestId("topic-add-sheet").waitFor();
    await page.getByTestId("topic-add-input").fill(name);
    await page.getByTestId("topic-add-submit").click();
    await page.getByTestId("places").waitFor({ state: "detached" });
  }
  await page.getByTestId("menu").click();
  await page.getByTestId("places").waitFor();
  await settledBox(page.getByTestId("places"));
  await page.getByTestId("topic-row-topic-3").waitFor();
  const list = await page.getByTestId("places-list").evaluate((node) => ({
    scrollHeight: node.scrollHeight,
    clientHeight: node.clientHeight,
  }));
  expect(list.scrollHeight).toBeLessThanOrEqual(list.clientHeight);
  await page.setViewportSize({ width: 393, height: 420 });
  const compact = await page.getByTestId("places-list").evaluate((node) => ({
    scrollHeight: node.scrollHeight,
    clientHeight: node.clientHeight,
  }));
  expect(compact.scrollHeight).toBeGreaterThan(compact.clientHeight);
  expect(await inView(page, page.getByTestId("place-settings"))).toBe(true);
}, 15_000);

async function rowOrder(page: Page): Promise<string[]> {
  const rows = ["work", "trip"].map(async (id) => ({
    id,
    y: (await settledBox(page.getByTestId(`topic-row-${id}`))).y,
  }));
  const placed = await Promise.all(rows);
  return placed.toSorted((a, b) => a.y - b.y).map((row) => row.id);
}

test("a channel held and dragged stays where it is let go, and a pull left still shuts the panel", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?channels=5&places=1", {
    scheme: "light",
    scale: 1,
  });
  await page.getByTestId("topic-row-trip").waitFor();
  expect(await rowOrder(page)).toEqual(["work", "trip"]);

  await dragRow(page, "topic-row-work", 200, false);
  expect(await rowOrder(page)).toEqual(["trip", "work"]);
  await page.mouse.up();
  await Bun.sleep(400);
  expect(await rowOrder(page)).toEqual(["trip", "work"]);
  expect(await page.getByTestId("places").count()).toBe(1);

  const row = await settledBox(page.getByTestId("topic-row-trip"));
  await slide(page, { x: row.x + row.width / 2, y: row.y + 10 }, -200);
  await page.getByTestId("places").waitFor({ state: "detached" });
}, 15_000);

test("a finger scrolls the channels until it holds one, which then moves under it", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?channels=5&places=1", {
    scheme: "light",
    scale: 1,
  });
  await page.setViewportSize({ width: PHONE.width, height: 420 });
  const work = page.getByTestId("topic-row-work");
  await work.waitFor();
  const scrolled = async () =>
    await page.getByTestId("places-list").evaluate((list) => list.scrollTop);
  const on = async () => {
    const box = await settledBox(work);
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };

  await finger(page, await on(), { y: -70 });
  expect(await soon(async () => (await scrolled()) > 0)).toBe(true);
  expect(await rowOrder(page)).toEqual(["work", "trip"]);
  const held = await on();
  const before = await scrolled();
  await finger(page, held, { y: 90 }, 500);
  await Bun.sleep(400);
  expect(await rowOrder(page)).toEqual(["trip", "work"]);
  expect(await scrolled()).toBe(before);
}, 15_000);

test("a routine opened from far down its page is brought into view", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/", { scheme: "light", scale: 1 });
  await page.goto(new URL("/routines?more=30&id=more-30", page.url()).href);
  await page.getByTestId("routine-sought").waitFor();
  const box = await settledBox(page.getByTestId("routine-sought"));
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.y + box.height).toBeLessThanOrEqual(PHONE.height);
});

test("the settings sit at the foot of the places, under the list", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-skills").waitFor();
  const panel = await settledBox(page.getByTestId("places"));
  const settings = await settledBox(page.getByTestId("place-settings"));
  const last = await settledBox(page.getByTestId("place-skills"));
  expect(settings.y).toBeGreaterThan(last.y + last.height);
  expect(settings.y + settings.height).toBeGreaterThan(PHONE.height - 80);
  expect(settings.x).toBeGreaterThanOrEqual(panel.x);
  await page.getByTestId("place-settings").click();
  await page.getByTestId("settings").waitFor();
});

test("the search of the places finds what was said and marks the words", async () => {
  const page = await opened("dark");
  await page.getByTestId("menu").click();
  await page.getByTestId("place-find").click();
  await page.getByTestId("find-blank").waitFor();
  const field = await settledBox(page.getByTestId("find-input"));
  expect(field.y).toBeGreaterThan(PHONE.height - 120);
  await page.getByTestId("find-input").fill("가족 여행");
  await page.getByTestId("find-hit").first().waitFor();
  expect(await page.getByTestId("find-hit").count()).toBe(1);
  expect(await page.getByTestId("find-mark").allInnerTexts()).toEqual(["가족"]);
  await page.getByTestId("find-input").fill("없는말");
  await page.getByTestId("find-none").waitFor();
  await page.getByTestId("find-input").fill("");
  await page.getByTestId("find-blank").waitFor();
  await page.getByTestId("find-close").click();
  await page.getByTestId("composer").waitFor();
  expect(await page.getByTestId("places").count()).toBe(0);
});

async function foundLine(page: Page) {
  await page.getByTestId("menu").click();
  await page.getByTestId("place-find").click();
  await page.getByTestId("find-input").fill("점심에");
  await page.getByTestId("find-hit").first().click();
  await page.getByTestId("sought").waitFor();
  return page.getByTestId("line").filter({ has: page.getByTestId("sought") });
}

test("a found line opens the conversation around it with the line in view", async () => {
  const page = await opened("light");
  const sought = await foundLine(page);
  const words = await sought.innerText();
  expect(words).toContain("가");
  expect(words).not.toContain("네,");
  const box = await sought.boundingBox();
  expect(box?.y ?? -1).toBeGreaterThanOrEqual(0);
  expect((box?.y ?? 0) + (box?.height ?? 0)).toBeLessThanOrEqual(PHONE.height);
});

test("scrolling up from a found line reads further back", async () => {
  const page = await opened("light");
  await foundLine(page);
  const before = await page.getByTestId("line").count();
  expect(before).toBeLessThan(16);
  await page.mouse.move(PHONE.width / 2, PHONE.height / 2);
  await page.mouse.wheel(0, -4000);
  await page.waitForFunction(
    (count) => document.querySelectorAll('[data-testid="line"]').length > count,
    before,
  );
});

test("searching waits while the PC has not answered", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?quiet=1", { scheme: "light", scale: 1 });
  await page.getByTestId("menu").click();
  await page.getByTestId("place-find").click();
  await page.getByTestId("find-blank").waitFor();
  await page.getByTestId("find-input").fill("가족 여행");
  await page.getByTestId("page-waiting").waitFor();
  expect((await settledBox(page.getByTestId("find-input"))).y).toBeGreaterThan(
    PHONE.height - 120,
  );
});

test("searching says the PC is away once cut off", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?away=1", { scheme: "light", scale: 1 });
  await page.getByTestId("menu").click();
  await page.getByTestId("place-find").click();
  await page.getByTestId("find-blank").waitFor();
  await page.getByTestId("find-input").fill("가족 여행");
  await page.getByTestId("page-away").waitFor();
  expect((await settledBox(page.getByTestId("find-input"))).y).toBeGreaterThan(
    PHONE.height - 120,
  );
});

test("a past conversation waits while the PC has not answered", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?quiet=1", { scheme: "light", scale: 1 });
  await page.goto(new URL("/past?quiet=1", page.url()).href);
  await page.getByTestId("page-waiting").waitFor();
});

test("a past conversation says the PC is away once cut off", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?away=1", { scheme: "light", scale: 1 });
  await page.goto(new URL("/past?away=1", page.url()).href);
  await page.getByTestId("page-away").waitFor();
});

const WHEEL = 400;

type Frame = {
  readonly shown: boolean;
  readonly left: number;
  readonly lines: number;
  readonly head: string;
  readonly last: string;
};

async function filmed(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const frames: Frame[] = [];
    Reflect.set(window, "frames_", frames);
    function look() {
      const list = document.querySelector(
        '[data-testid="talk"] [data-testid="lines"]',
      );
      if (list instanceof HTMLElement) {
        const said = list.querySelectorAll('[data-testid="line"]');
        const lines = said.length;
        let shown = lines > 0;
        for (
          let node: HTMLElement | null = list;
          node !== null;
          node = node.parentElement
        ) {
          if (getComputedStyle(node).opacity === "0") {
            shown = false;
          }
        }
        frames.push({
          shown,
          left: list.scrollHeight - list.clientHeight - list.scrollTop,
          lines,
          head:
            document.querySelector('[data-testid="head"]')?.textContent ?? "",
          last:
            said[lines - 1]?.querySelector('[data-testid="said"]')
              ?.textContent ?? "",
        });
      }
      requestAnimationFrame(look);
    }
    requestAnimationFrame(look);
  });
}

function isFrame(value: unknown): value is Frame {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof Reflect.get(value, "shown") === "boolean" &&
    typeof Reflect.get(value, "left") === "number" &&
    typeof Reflect.get(value, "lines") === "number" &&
    typeof Reflect.get(value, "head") === "string" &&
    typeof Reflect.get(value, "last") === "string"
  );
}

async function framesOf(page: Page): Promise<readonly Frame[]> {
  const frames: unknown = await page.evaluate(() =>
    Reflect.get(window, "frames_"),
  );
  return Array.isArray(frames) ? frames.filter(isFrame) : [];
}

test("a long record opens at its latest line and never scrolls down through it", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open(
    "/?backlog=3000",
    { scheme: "light", scale: 1 },
    filmed,
  );
  const last = saying(
    page,
    "3000. ‘바다로 가는 길’이었어요. 다 읽으면 다음 책도 골라 드릴게요.",
  );
  await last.waitFor({ timeout: 30_000 });
  await Bun.sleep(1500);
  expect(await inView(page, last)).toBe(true);
  const shown = (await framesOf(page)).filter((frame) => frame.shown);
  expect(shown.length).toBeGreaterThan(0);
  expect(shown.filter((frame) => frame.left > 2)).toEqual([]);
}, 60_000);

test("a record the PC sends again after the link dropped stays shown at its latest line", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const drops = 1500;
  const page = await web.open(
    `/?backlog=300&drops=${String(drops)}`,
    { scheme: "light", scale: 1 },
    filmed,
  );
  const last = saying(
    page,
    "300. 우유, 달걀, 사과, 식빵을 넣어 뒀어요. 더 넣을 게 있으면 말해 주세요.",
  );
  await last.waitFor();
  await Bun.sleep(drops + (RETRY_MS[0] ?? 0) + 1500);
  expect(await inView(page, last)).toBe(true);
  const frames = await framesOf(page);
  const since = frames.slice(frames.findIndex((frame) => frame.shown));
  const grown = steps(since.map((frame) => frame.lines));
  expect(grown[0]).toBeGreaterThan(0);
  expect(grown[0]).toBeLessThan(SHOWN_FIRST);
  expect(grown.at(-1)).toBeGreaterThanOrEqual(SHOWN_FIRST);
  expect(since.filter((frame) => !frame.shown)).toEqual([]);
  expect(since.filter((frame) => frame.left > 2)).toEqual([]);
  expect(
    grown
      .slice(1)
      .filter((lines, at) => lines - (grown[at] ?? 0) !== OLDER_FILLED),
  ).toEqual([]);
}, 20_000);

test("lines the PC took while the link was down show in one step, never scrolled through", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const drops = 1500;
  const page = await web.open(
    `/?backlog=300&drops=${String(drops)}&grows=40`,
    { scheme: "light", scale: 1 },
    filmed,
  );
  await saying(
    page,
    "300. 우유, 달걀, 사과, 식빵을 넣어 뒀어요. 더 넣을 게 있으면 말해 주세요.",
  ).waitFor();
  const last = saying(
    page,
    "340. 우유, 달걀, 사과, 식빵을 넣어 뒀어요. 더 넣을 게 있으면 말해 주세요.",
  );
  await last.waitFor();
  await Bun.sleep(1500);
  expect(await inView(page, last)).toBe(true);
  const frames = await framesOf(page);
  const since = frames.slice(frames.findIndex((frame) => frame.shown));
  const passed = new Set(
    since.filter((frame) => frame.left > 2).map((frame) => frame.left),
  );
  expect(since.length).toBeGreaterThan(0);
  expect(since.filter((frame) => !frame.shown)).toEqual([]);
  const grown = steps(since.map((frame) => frame.lines));
  const added = grown.map((lines, at) => lines - (grown[at - 1] ?? 0));
  expect(added[0]).toBeLessThan(SHOWN_FIRST);
  expect(added.slice(1).filter((lines) => lines % OLDER_FILLED !== 0)).toEqual(
    [],
  );
  expect(Math.max(...added.slice(1))).toBeGreaterThanOrEqual(40);
  expect(grown.at(-1)).toBeGreaterThanOrEqual(SHOWN_FIRST + 40);
  expect(passed.size).toBeLessThan(2);
}, 20_000);

const OLDER_FILLED = 20;

function steps<T>(values: readonly T[]): readonly T[] {
  return values.filter((value, index) => value !== values[index - 1]);
}

async function toTopic(page: Page, row: string) {
  await page.getByTestId("menu").click();
  await page.getByTestId(row).click();
  await page.getByTestId("places-shut").waitFor({ state: "attached" });
  await Bun.sleep(300);
}

async function addTopic(page: Page, name: string) {
  await page.getByTestId("menu").click();
  await page.getByTestId("topic-add").click();
  await page.getByTestId("topic-add-input").fill(name);
  await page.getByTestId("topic-add-submit").click();
  await page.getByTestId("places-shut").waitFor({ state: "attached" });
  await Bun.sleep(300);
}

function seenThrough(frames: readonly Frame[]) {
  return steps(
    frames.map(
      ({ head, last }) =>
        `${head}: ${last.replaceAll("\u2060", "").slice(0, 3).trim()}`,
    ),
  );
}

test("another channel takes the place of the one shown in one step, with its name, at its latest line", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open(
    "/?channels=60&backlog=300",
    { scheme: "light", scale: 1 },
    filmed,
  );
  const last = page.getByTestId("line").last();
  await last.waitFor();
  await toTopic(page, "topic-row-work");
  await toTopic(page, "topic-row-trip");
  await toTopic(page, "topic-row-work");
  await toTopic(page, "topic-default");
  expect(await inView(page, last)).toBe(true);
  const frames = await framesOf(page);
  const since = frames.slice(frames.findIndex((frame) => frame.shown));
  expect(since.filter((frame) => !frame.shown)).toEqual([]);
  expect(since.filter((frame) => frame.left > 2)).toEqual([]);
  expect(seenThrough(since)).toEqual([
    "도토리: 300",
    "가계부 앱 개발: 가계부",
    "제주 여행: 제주",
    "가계부 앱 개발: 가계부",
    "도토리: 300",
  ]);
}, 20_000);

test("a channel come back to is the one left, not drawn again", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?channels=60&backlog=300", {
    scheme: "light",
    scale: 1,
  });
  const last = page.getByTestId("talk").getByTestId("line").last();
  await last.waitFor();
  const drawn = await last.elementHandle();
  await toTopic(page, "topic-row-work");
  expect(await drawn?.isVisible()).toBe(false);
  await toTopic(page, "topic-default");
  expect(await drawn?.isVisible()).toBe(true);
  expect(await inView(page, last)).toBe(true);
  await say(page, "돌아왔어");
  expect(await inView(page, saying(page, "돌아왔어"))).toBe(true);
}, 20_000);

for (const [browser, prepared] of [
  ["a browser that anchors a list", undefined],
  ["Safari, which does not", unanchored],
] as const) {
  test(`a channel left while reading back comes back at that place, in ${browser}`, async () => {
    if (web === null) {
      throw new Error("the web build did not start");
    }
    const page = await web.open(
      "/?channels=60&backlog=300",
      { scheme: "light", scale: 1 },
      prepared,
    );
    const talk = page.getByTestId("talk");
    await talk.getByTestId("line").last().waitFor();
    await saying(page, OLDEST_SHOWN).waitFor({ state: "attached" });
    await thrownUp(page);
    const read = await talk.getByTestId("line").elementHandles();
    const middle = read[Math.floor(read.length / 2)];
    await middle?.scrollIntoViewIfNeeded();
    await page.getByTestId("to-latest").click({ trial: true });
    const before = await middle?.boundingBox();
    await toTopic(page, "topic-row-work");
    expect(await page.getByTestId("to-latest").isEnabled()).toBe(false);
    await toTopic(page, "topic-default");
    expect((await middle?.boundingBox())?.y).toBe(before?.y ?? 0);
    await page.getByTestId("to-latest").click();
    const last = talk.getByTestId("line").last();
    expect(await soon(() => inView(page, last))).toBe(true);
  }, 20_000);
}

test("a phone that starts again shows what it kept until the PC's newer lines come", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open(
    "/?keeps=290&backlog=300",
    { scheme: "light", scale: 1 },
    filmed,
  );
  await saying(
    page,
    "300. 우유, 달걀, 사과, 식빵을 넣어 뒀어요. 더 넣을 게 있으면 말해 주세요.",
  ).waitFor();
  await Bun.sleep(500);
  const frames = await framesOf(page);
  const since = frames.slice(frames.findIndex((frame) => frame.shown));
  expect(since.filter((frame) => !frame.shown)).toEqual([]);
  expect(steps(since.map((frame) => frame.last.slice(0, 4)))).toEqual([
    "290.",
    "300.",
  ]);
  expect(
    new Set(since.filter((frame) => frame.left > 2).map((frame) => frame.left))
      .size,
  ).toBeLessThan(2);
}, 20_000);

test("what the phone kept shows at its latest line with no PC in reach", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?keeps=60&away=1", {
    scheme: "light",
    scale: 1,
  });
  const last = page.getByTestId("line").last();
  await last.waitFor();
  expect(await last.textContent()).toContain("60.");
  expect(await soon(() => inView(page, last))).toBe(true);
  await page.getByTestId("composer").fill("안녕");
  expect(await page.getByTestId("send").isDisabled()).toBe(true);
}, 20_000);

test("a phone the owner took away on a PC clears the conversation it kept", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open(
    "/?keeps=60&removed=1500",
    { scheme: "light", scale: 1 },
    filmed,
  );
  const lines = page.getByTestId("line");
  await lines.first().waitFor();
  expect(await soon(async () => (await lines.count()) === 0)).toBe(true);
  await Bun.sleep(1500);
  expect(await lines.count()).toBe(0);
  expect(await page.getByTestId("talk-arriving").count()).toBe(0);
  expect((await framesOf(page)).some((frame) => frame.lines > 0)).toBe(true);
}, 20_000);

test("older lines of a long record fill in above as it is scrolled up, without moving what shows", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?backlog=300", { scheme: "light", scale: 1 });
  const lines = page.getByTestId("line");
  await saying(
    page,
    "300. 우유, 달걀, 사과, 식빵을 넣어 뒀어요. 더 넣을 게 있으면 말해 주세요.",
  ).waitFor();
  const first = await lines.count();
  const top = saying(page, "241. 내일 아침 일곱 시에 깨워 줄래?");
  await page.mouse.move(200, 400);
  let before = 0;
  for (
    let turns = 0;
    turns < 40 && (await lines.count()) === first;
    turns += 1
  ) {
    before = (await top.boundingBox())?.y ?? 0;
    await page.mouse.wheel(0, -WHEEL);
    await Bun.sleep(100);
  }
  expect(await lines.count()).toBeGreaterThan(first);
  await Bun.sleep(300);
  const moved = ((await top.boundingBox())?.y ?? 0) - before;
  expect(moved).toBeGreaterThanOrEqual(-2);
  expect(moved).toBeLessThanOrEqual(WHEEL + 2);
}, 20_000);

async function unanchored(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const known = CSS.supports.bind(CSS);
    Reflect.set(
      CSS,
      "supports",
      (name: string, value: string) =>
        name !== "overflow-anchor" && known(name, value),
    );
    addEventListener("DOMContentLoaded", () => {
      document.head.insertAdjacentHTML(
        "beforeend",
        "<style>*{overflow-anchor:none!important}</style>",
      );
    });
  });
}

async function thrownUp(page: Page) {
  const list = page.getByTestId("lines");
  while (
    !(await list.evaluateAll(
      ([shown, arriving]) =>
        arriving === undefined && (shown?.scrollTop ?? 0) !== 0,
    ))
  ) {
    await Bun.sleep(20);
  }
  const oldest = await page.getByTestId("line").first().elementHandle();
  const first = await page.getByTestId("line").count();
  const before = await list.evaluate((node) => {
    node.scrollTop = 0;
    return node.querySelector('[data-testid="line"]')?.getBoundingClientRect()
      .top;
  });
  while ((await page.getByTestId("line").count()) === first) {
    await Bun.sleep(20);
  }
  await Bun.sleep(300);
  return ((await oldest?.boundingBox())?.y ?? 0) - (before ?? 0);
}

const OLDEST_SHOWN = "241. 내일 아침 일곱 시에 깨워 줄래?";

for (const [browser, before] of [
  ["a browser that anchors a list", undefined],
  ["Safari, which does not", unanchored],
] as const) {
  test(`a list thrown to its very top keeps the line it shows while older ones fill in above, in ${browser}`, async () => {
    if (web === null) {
      throw new Error("the web build did not start");
    }
    const page = await web.open(
      "/?backlog=300",
      { scheme: "light", scale: 1 },
      before,
    );
    expect(Math.abs(await thrownUp(page))).toBeLessThanOrEqual(2);
    expect(Math.abs(await thrownUp(page))).toBeLessThanOrEqual(2);
  }, 20_000);
}

test("a quote leads back to a line that is not loaded yet, in Safari too", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open(
    "/?channels=60&backlog=300",
    { scheme: "light", scale: 1 },
    unanchored,
  );
  const quoted = saying(page, OLDEST_SHOWN);
  await quoted.waitFor({ state: "attached" });
  await thrownUp(page);
  const bubble = await quoted.getByTestId("said").boundingBox();
  const y = (bubble?.y ?? 0) + (bubble?.height ?? 0) / 2;
  await slide(page, { x: (bubble?.x ?? 0) + 40, y }, -FULL_PULL);
  await say(page, "answer");
  await toTopic(page, "topic-row-work");
  await toTopic(page, "topic-row-trip");
  await addTopic(page, "여행");
  await addTopic(page, "운동");
  await toTopic(page, "topic-default");
  expect(await quoted.count()).toBe(0);
  const answer = saying(page, "answer").filter({ visible: true });
  expect(await inView(page, answer)).toBe(true);
  await answer.getByTestId("quote").click();
  expect(await soon(() => inView(page, quoted))).toBe(true);
  await Bun.sleep(500);
  expect(await inView(page, quoted)).toBe(true);
}, 20_000);

async function slack(line: Locator): Promise<number> {
  return await line.evaluate((element) => {
    const said = element.querySelector('[data-testid="said"]');
    const bubble = said?.parentElement;
    if (!(said instanceof HTMLElement) || !(bubble instanceof HTMLElement)) {
      return Number.NaN;
    }
    const range = document.createRange();
    range.selectNodeContents(said);
    const rects = [...range.getClientRects()];
    const widest =
      Math.max(...rects.map((rect) => rect.right)) -
      Math.min(...rects.map((rect) => rect.left));
    const look = getComputedStyle(bubble);
    const inner =
      bubble.getBoundingClientRect().width -
      Number.parseFloat(look.paddingLeft) -
      Number.parseFloat(look.paddingRight);
    return inner - widest;
  });
}

test("my words that wrap are as wide as their widest line, at every phone width", async () => {
  const page = await opened("light");
  const words =
    "오늘 저녁에는 동네 공원을 한 바퀴 걷고 돌아와서 따뜻한 차를 마시려고 해";
  await say(page, words);
  const line = saying(page, words);
  for (const width of [320, 393, 430]) {
    await page.setViewportSize({ width, height: PHONE.height });
    await Bun.sleep(300);
    const box = await line.getByTestId("said").boundingBox();
    expect(box?.height ?? 0).toBeGreaterThan(40);
    expect(await soon(async () => (await slack(line)) < 1)).toBe(true);
  }
}, 15_000);

test("a reply that wraps or holds more than a line takes the whole width, and one line hugs its words", async () => {
  const page = await opened("light");
  const words =
    "오늘 저녁에는 동네 공원을 한 바퀴 걷고 돌아와서 따뜻한 차를 마시려고 해";
  await say(page, "했어");
  await say(page, words);
  await say(page, SAMPLE_WRAP_ASK);
  await page.getByText(drawnAs("바뀐 장소로"), { exact: false }).waitFor();
  const wrapped = [saying(page, `${words}?`), page.getByTestId("line").last()];
  const short = saying(page, "했어?");
  const shares = async (line: Locator) => {
    const bubble = await line.getByTestId("said").locator("..").boundingBox();
    const row = await line.boundingBox();
    return (bubble?.width ?? 0) / (row?.width ?? 1);
  };
  for (const width of [320, 393, 430]) {
    await page.setViewportSize({ width, height: PHONE.height });
    await Bun.sleep(300);
    for (const line of wrapped) {
      expect(await shares(line)).toBeCloseTo(1, 2);
    }
    expect(await shares(short)).toBeLessThan(0.4);
  }
}, 15_000);

test("the cells of a table's column line up from row to row", async () => {
  const page = await opened("light");
  await say(page, SAMPLE_ASK);
  const reply = page.getByTestId("said").last();
  const right = async (text: string) => {
    const box = await reply.getByText(drawnAs(text)).last().boundingBox();
    return (box?.x ?? 0) + (box?.width ?? 0);
  };
  await reply.getByText(drawnAs("1시간")).last().waitFor();
  expect(await right("30분")).toBeGreaterThan(0);
  expect(await right("30분")).toBeCloseTo(await right("1시간"), 0);
});

test("a long address or a long name in a table stays inside the reply", async () => {
  const page = await opened("light");
  await say(page, SAMPLE_CODE_ASK);
  const reply = page.getByTestId("said").last();
  const address = reply.getByText("https://example.com/menus", {
    exact: false,
  });
  await address.last().waitFor();
  const side = async (part: Locator) => {
    const box = await part.boundingBox();
    return (box?.x ?? 0) + (box?.width ?? 0);
  };
  const edge = await side(reply);
  const drawn = await address
    .last()
    .evaluate((part) => part.scrollWidth - part.clientWidth);
  expect(drawn).toBeLessThanOrEqual(0);
  expect(await side(address.last())).toBeLessThan(edge);
  for (const code of await reply.getByTestId("inline-code").all()) {
    expect(await side(code)).toBeLessThanOrEqual(edge);
  }
});

test("the topic add and menu icons of every channel line up on the right edge", async () => {
  const page = await opened("light");
  await page.getByTestId("menu").click();
  await settledBox(page.getByTestId("places"));
  await page.getByTestId("topic-add").click();
  await page.getByTestId("topic-add-input").fill("여행");
  await page.getByTestId("topic-add-submit").click();
  await page.getByTestId("places").waitFor({ state: "detached" });
  await page.getByTestId("menu").click();
  await settledBox(page.getByTestId("places"));
  await page.getByTestId("topic-row-topic-1").waitFor();
  await page.getByTestId("topic-default").click();
  await page.getByTestId("places").waitFor({ state: "detached" });
  await page.getByTestId("menu").click();
  await settledBox(page.getByTestId("places"));
  await page.getByTestId("topic-default-mark").waitFor();
  await page.getByTestId("topic-more-default").waitFor();
  await page.getByTestId("topic-more-topic-1").waitFor();
  const find = await settledBox(page.getByTestId("place-find"));
  const add = await settledBox(page.getByTestId("topic-add"));
  const main = await settledBox(page.getByTestId("topic-more-default"));
  const more = await settledBox(page.getByTestId("topic-more-topic-1"));
  const center = (box: { readonly x: number; readonly width: number }) =>
    box.x + box.width / 2;
  expect(Math.abs(center(add) - center(find))).toBeLessThanOrEqual(0.5);
  expect(Math.abs(center(main) - center(add))).toBeLessThanOrEqual(0.5);
  expect(Math.abs(center(more) - center(add))).toBeLessThanOrEqual(0.5);
}, 15_000);

async function pagesOpened(page: Page): Promise<readonly string[]> {
  const pages: string[] = [];
  await page.route("https://example.com/**", (route) => {
    pages.push(route.request().url());
    return route.fulfill({ status: 204 });
  });
  return pages;
}

test("a link in a message opens its page on a tap, and holding it only opens the menu", async () => {
  const page = await opened("light");
  const pages = await pagesOpened(page);
  await say(page, SAMPLE_LINK_ASK);
  const links = page.getByTestId("said").last().getByTestId("link");
  await links.first().waitFor();
  await links.first().click();
  await expect.poll(() => pages).toEqual([SAMPLE_LINK_PAGE]);
  await links.last().click();
  await expect.poll(() => pages).toEqual([SAMPLE_LINK_PAGE, SAMPLE_LINK_CODE]);

  await links.first().hover();
  await page.mouse.down();
  await page.getByTestId("line-menu").waitFor();
  await page.mouse.up();
  await page.getByTestId("scrim").click({ position: { x: 5, y: 5 } });
  await page.getByTestId("line-menu").waitFor({ state: "detached" });
  await say(page, `${SAMPLE_LINK_ADDRESS} 여기야`);
  await page.getByTestId("link").getByText(SAMPLE_LINK_ADDRESS).last().click();
  await expect.poll(() => pages.slice(2)).toEqual([SAMPLE_LINK_ADDRESS]);
});

test("a channel's own instructions are written from its menu, and typed text stays until it is saved or canceled", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?channels=2", { scheme: "light", scale: 1 });
  const start = async () => {
    await page.getByTestId("topic-more-trip").click();
    await page.getByTestId("topic-menu-instructions").click();
    await settledBox(page.getByTestId("topic-instructions-sheet"));
  };
  const input = page.getByTestId("topic-instructions-input");
  await page.getByTestId("menu").click();
  await settledBox(page.getByTestId("places"));
  await page.getByTestId("topic-more-default").click();
  await page.getByTestId("topic-menu-instructions").waitFor();
  expect(await page.getByTestId("topic-menu-remove").count()).toBe(0);
  await page.getByTestId("topic-menu-away").click();
  await page.getByTestId("topic-menu").waitFor({ state: "detached" });

  await start();
  await input.fill("짧게 답해 줘");
  await page.getByTestId("sheet-away").click({ position: { x: 20, y: 20 } });
  await page.getByTestId("topic-instructions-submit").click();
  await input.waitFor({ state: "detached" });

  await start();
  expect(await input.inputValue()).toBe("짧게 답해 줘");
  await input.fill("가".repeat(2001));
  await page.getByTestId("topic-instructions-refused").waitFor();
  expect(await page.getByTestId("topic-instructions-submit").isDisabled()).toBe(
    true,
  );
  await page.getByTestId("topic-instructions-cancel").click();
  await input.waitFor({ state: "detached" });

  await start();
  await page.getByTestId("sheet-away").click({ position: { x: 20, y: 20 } });
  await input.waitFor({ state: "detached" });

  await page.getByTestId("topic-more-trip").click();
  await page.getByTestId("topic-menu-remove").click();
  await page.getByTestId("topic-remove-yes").click();
  await page.getByTestId("topic-row-trip").waitFor({ state: "detached" });
}, 20_000);

const UNBROKEN = [
  "https://example.com/garden/tomatoes/watering/schedule/2031/the-long-way-to-keep-plants-alive?from=notes&view=full",
  "abcdefghijklmnopqrstuvwxyz".repeat(4),
  "가나다라마바사아자차카타파하".repeat(5),
];

for (const size of [PHONE, DESKTOP]) {
  test(`words too long for a bubble go on in its next line, in a window ${String(size.width)} wide`, async () => {
    if (web === null) {
      throw new Error("the web build did not start");
    }
    const said = UNBROKEN.map((words) => `say=${encodeURIComponent(words)}`);
    const page = await web.open(`/?${said.join("&")}`, {
      scheme: "light",
      scale: 1,
      size,
    });
    const bubbles = page.getByTestId("said");
    await expect
      .poll(async () => await bubbles.count())
      .toBeGreaterThanOrEqual(UNBROKEN.length * 2);
    const room = await page
      .getByTestId("lines")
      .evaluate((list) => list.scrollWidth - list.clientWidth);
    expect(room).toBe(0);
  });
}

test("a field pressed by a finger has letters large enough that a phone does not zoom in", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const letters = async (size: typeof PHONE) => {
    const page = await web?.open("/", { scheme: "light", scale: 1, size });
    return await page
      ?.getByTestId("composer")
      .evaluate((field) => Number.parseFloat(getComputedStyle(field).fontSize));
  };
  expect(await letters(PHONE)).toBe(16);
  expect(await letters(DESKTOP)).toBe(14);
});

test("the composer keeps clear of the bar at the bottom of a phone", async () => {
  const page = await opened("light");
  const composer = page.getByTestId("composer-area");
  const before = await composer.boundingBox();
  const devtools = await page.context().newCDPSession(page);
  await devtools.send("Emulation.setSafeAreaInsetsOverride", {
    insets: { bottom: HOME_BAR },
  });
  await page.waitForFunction(
    ([top, bar]) => {
      const drawn = document.querySelector("[data-testid=composer-area]");
      return drawn?.getBoundingClientRect().top === top - bar;
    },
    [before?.y ?? 0, HOME_BAR] as const,
  );
});
