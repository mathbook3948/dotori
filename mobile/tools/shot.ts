import { parseArgs } from "node:util";
import { hold, say, swipe } from "./touch";
import { build, start, type Scheme } from "./web";

const SETTLE_MS = 400;

const { values, positionals } = parseArgs({
  args: Bun.argv.slice(2),
  allowPositionals: true,
  options: {
    scheme: { type: "string", default: "light" },
    scale: { type: "string", default: "1" },
    say: { type: "string", multiple: true, default: [] },
    swipe: { type: "string" },
    draft: { type: "string" },
    hold: { type: "string" },
    tap: { type: "string", multiple: true, default: [] },
    wait: { type: "string", default: String(SETTLE_MS) },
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
for (const words of values.say) {
  await say(page, words);
}
for (const target of values.tap) {
  await page.getByTestId(target).click();
}
if (values.swipe !== undefined) {
  await swipe(page, Number(values.swipe));
}
if (values.draft !== undefined) {
  await page.getByTestId("composer").fill(values.draft);
}
if (values.hold !== undefined) {
  await hold(page, Number(values.hold));
}
await page.waitForTimeout(Number(values.wait));
await page.screenshot({ path: out });
await web.close();
process.stdout.write(`${out}\n`);
