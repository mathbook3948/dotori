import { afterAll, beforeAll, expect, test } from "bun:test";
import { wordsFor } from "../src/words";
import { drawnAs, read } from "../tools/touch";
import { build, start, type Web } from "../tools/web";

const GOOD_CODE = "dotori://192.168.0.2:7000#a1b2c3d4e5f6";

let web: Web | null = null;

async function connecting() {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  return await web.open("/connect", { scheme: "light", scale: 1 });
}

beforeAll(async () => {
  await build();
  web = await start();
}, 180_000);

afterAll(async () => {
  await web?.close();
});

test("with no code typed the main button scans, and a code turns it to joining", async () => {
  const page = await connecting();
  expect(await page.getByTestId("join").count()).toBe(0);
  await page.getByTestId("code").fill("   ");
  expect(await page.getByTestId("join").count()).toBe(0);
  expect(await page.getByTestId("scan").isVisible()).toBe(true);
  await page.getByTestId("code").fill("nope");
  expect(await page.getByTestId("scan").count()).toBe(0);
  expect(await page.getByTestId("join").isEnabled()).toBe(true);
});

test("a first run greets, walks to the step that joins a PC, and back", async () => {
  if (web === null) {
    throw new Error("the web build did not start");
  }
  const page = await web.open("/?first", { scheme: "light", scale: 1 });
  await page.getByTestId("greeting").waitFor();
  await page
    .getByText(drawnAs(wordsFor("ko-KR").pcReply), { exact: true })
    .waitFor();
  await page.getByTestId("start").click();
  await page.getByTestId("code").waitFor();
  expect(await page.getByTestId("greeting").count()).toBe(0);
  await page.getByTestId("back").click();
  await page.getByTestId("greeting").waitFor();
  expect(await page.getByTestId("code").count()).toBe(0);
});

test("a paired phone going back from joining another PC returns to its chat", async () => {
  const page = await connecting();
  await page.getByTestId("back").click();
  await page.getByTestId("composer").waitFor();
  expect(await page.getByTestId("greeting").count()).toBe(0);
});

test("a code the PC cannot read says so and stays on the screen", async () => {
  const page = await connecting();
  await page.getByTestId("code").fill("nope");
  await page.getByTestId("join").click();
  await page.getByTestId("failure").waitFor();
  expect(await read(page.getByTestId("failure"))).toBe(
    wordsFor("ko-KR").unreadable,
  );
  expect(await page.getByTestId("code").inputValue()).toBe("nope");
});

test("a good code opens the chat", async () => {
  const page = await connecting();
  await page.getByTestId("code").fill(GOOD_CODE);
  await page.getByTestId("join").click();
  await page.getByTestId("composer").waitFor();
  expect(new URL(page.url()).pathname).toBe("/");
  expect(await page.getByTestId("failure").count()).toBe(0);
});

test("a page opened for the next test closes the one before it", async () => {
  const first = await connecting();
  await connecting();
  expect(first.isClosed()).toBe(true);
});

test("a camera the phone keeps from dotori says so on the screen", async () => {
  const page = await connecting();
  await page.getByTestId("scan").click();
  await page.getByTestId("camera-off").waitFor();
  expect(await read(page.getByTestId("camera-off"))).toBe(
    wordsFor("ko-KR").cameraOff,
  );
  expect(new URL(page.url()).pathname).toBe("/connect");
});
