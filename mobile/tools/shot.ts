import { parseArgs } from "node:util";
import { build, open, type Scheme } from "./web";

const { values, positionals } = parseArgs({
  args: Bun.argv.slice(2),
  allowPositionals: true,
  options: {
    scheme: { type: "string", default: "light" },
    scale: { type: "string", default: "1" },
    say: { type: "string", multiple: true, default: [] },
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
const app = await open(route, { scheme, scale: Number(values.scale) });
const composer = app.page.getByTestId("composer");
for (const [index, words] of values.say.entries()) {
  await composer.fill(words);
  await composer.press("Enter");
  await app.page
    .getByTestId("line")
    .nth(index * 2 + 1)
    .waitFor();
}
await app.page.screenshot({ path: out });
await app.close();
process.stdout.write(`${out}\n`);
