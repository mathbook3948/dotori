import { parseArgs } from "node:util";
import { hold, say, swipe } from "./touch";
import { build, start, type Scheme } from "./web";

const SETTLE_MS = 400;

const { values, positionals, tokens } = parseArgs({
  args: Bun.argv.slice(2),
  allowPositionals: true,
  tokens: true,
  options: {
    scheme: { type: "string", default: "light" },
    scale: { type: "string", default: "1" },
    say: { type: "string", multiple: true },
    swipe: { type: "string", multiple: true },
    draft: { type: "string", multiple: true },
    hold: { type: "string", multiple: true },
    tap: { type: "string", multiple: true },
    wait: { type: "string", multiple: true },
    out: { type: "string" },
    "no-build": { type: "boolean", default: false },
  },
});

const route = positionals[0] ?? "/";
const scheme: Scheme = values.scheme === "dark" ? "dark" : "light";
const out =
  values.out ?? `shots/${route.replaceAll("/", "_") || "_"}-${scheme}.png`;

if (!values["no-build"]) {
  await build();
}
const web = await start();
const page = await web.open(route, { scheme, scale: Number(values.scale) });
const steps: Readonly<Record<string, (value: string) => Promise<void>>> = {
  say: (words) => say(page, words),
  tap: (target) => page.getByTestId(target).click(),
  swipe: (line) => swipe(page, Number(line)),
  draft: (words) => page.getByTestId("composer").fill(words),
  hold: (line) => hold(page, Number(line)),
  wait: (ms) => page.waitForTimeout(Number(ms)),
};
for (const token of tokens) {
  if (token.kind === "option") {
    await steps[token.name]?.(token.value ?? "");
  }
}
await page.waitForTimeout(SETTLE_MS);
await page.screenshot({ path: out });
await web.close();
process.stdout.write(`${out}\n`);
