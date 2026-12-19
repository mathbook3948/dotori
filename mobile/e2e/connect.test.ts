import { afterAll, beforeAll, expect, test } from "bun:test";
import { wordsFor } from "../src/words";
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

test("joining waits for a code", async () => {
  const page = await connecting();
  await expect(page.getByTestId("join").isDisabled()).resolves.toBe(true);
  await page.getByTestId("code").fill("   ");
  await expect(page.getByTestId("join").isDisabled()).resolves.toBe(true);
});

test("a code the PC cannot read says so and stays on the screen", async () => {
  const page = await connecting();
  await page.getByTestId("code").fill("nope");
  await page.getByTestId("join").click();
  await page.getByTestId("failure").waitFor();
  await expect(page.getByTestId("failure").textContent()).resolves.toBe(
    wordsFor("ko-KR").unreadable,
  );
  await expect(page.getByTestId("code").inputValue()).resolves.toBe("nope");
});

test("a good code opens the chat", async () => {
  const page = await connecting();
  await page.getByTestId("code").fill(GOOD_CODE);
  await page.getByTestId("join").click();
  await page.getByTestId("composer").waitFor();
  expect(new URL(page.url()).pathname).toBe("/");
  await expect(page.getByTestId("failure").count()).resolves.toBe(0);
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
  await expect(page.getByTestId("camera-off").textContent()).resolves.toBe(
    wordsFor("ko-KR").cameraOff,
  );
  expect(new URL(page.url()).pathname).toBe("/connect");
});
