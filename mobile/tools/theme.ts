import { $ } from "bun";

const design = new URL("../../DESIGN.md", import.meta.url);
const target = new URL("../src/theme.gen.ts", import.meta.url);

type Tree = { readonly [key: string]: Tree | string | number };

function frontMatter(text: string): Tree {
  const [, matter] = text.split(/^---$/m);
  if (matter === undefined) {
    throw new Error("DESIGN.md starts without front matter");
  }
  return parse(Bun.YAML.parse(matter));
}

function parse(value: unknown): Tree {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("DESIGN.md front matter is not a map of maps");
  }
  return Object.fromEntries(
    Object.entries(value).map(([key, inner]) => [
      key,
      typeof inner === "string" || typeof inner === "number"
        ? inner
        : parse(inner),
    ]),
  );
}

function section(tree: Tree, key: string): Tree {
  const found = tree[key];
  if (found === undefined || typeof found !== "object") {
    throw new Error(`DESIGN.md has no \`${key}\` map`);
  }
  return found;
}

function pixels(tree: Tree): Tree {
  return Object.fromEntries(
    Object.entries(tree).map(([key, value]) => [
      key,
      typeof value === "object"
        ? pixels(value)
        : typeof value === "string" && value.endsWith("px")
          ? Number(value.slice(0, -2))
          : value,
    ]),
  );
}

export function render(text: string): string {
  const matter = frontMatter(text);
  const tokens = {
    colors: section(matter, "colors"),
    typography: pixels(section(matter, "typography")),
    rounded: pixels(section(matter, "rounded")),
    spacing: pixels(section(matter, "spacing")),
    motion: section(matter, "motion"),
    feature: section(matter, "feature"),
    size: pixels(section(matter, "size")),
  };
  return `export const tokens = ${JSON.stringify(tokens)} as const;\n`;
}

export async function generated(): Promise<string> {
  const source = render(await Bun.file(design).text());
  return await $`bun fmt --stdin-filepath src/theme.gen.ts < ${new Response(source)}`.text();
}

if (import.meta.main) {
  const fresh = await generated();
  if (Bun.argv.includes("--check")) {
    if (fresh !== (await Bun.file(target).text())) {
      process.stderr.write(
        "src/theme.gen.ts is stale: run `bun tools/theme.ts`\n",
      );
      process.exit(1);
    }
  } else {
    await Bun.write(target, fresh);
  }
}
