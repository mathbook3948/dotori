import { transformAsync, type TransformCaller } from "@babel/core";
import { Glob } from "bun";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));

const caller: TransformCaller & {
  readonly supportsReactCompiler: true;
  readonly platform: string;
} = {
  name: "dotori-compiler-check",
  supportsReactCompiler: true,
  platform: "ios",
};

export async function compile(source: string, filename: string): Promise<void> {
  await transformAsync(source, {
    filename,
    root,
    cwd: root,
    babelrc: false,
    configFile: `${root}babel.config.js`,
    caller,
    code: false,
  });
}

async function refusals(): Promise<string[]> {
  const found: string[] = [];
  for await (const path of new Glob("{app,src}/**/*.{ts,tsx}").scan(root)) {
    if (path.includes(".test.")) {
      continue;
    }
    try {
      await compile(await Bun.file(`${root}${path}`).text(), `${root}${path}`);
    } catch (error) {
      found.push(error instanceof Error ? error.message : String(error));
    }
  }
  return found;
}

if (import.meta.main) {
  const found = await refusals();
  for (const refusal of found) {
    process.stderr.write(`${refusal}\n\n`);
  }
  process.exit(found.length === 0 ? 0 : 1);
}
