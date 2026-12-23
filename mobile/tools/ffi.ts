import { $ } from "bun";
import { ubrn } from "./ubrn";
import { fileURLToPath } from "node:url";

const repo = fileURLToPath(new URL("../..", import.meta.url));
const mobile = fileURLToPath(new URL("..", import.meta.url));

const LIBRARIES: Readonly<Record<string, string>> = {
  darwin: "libdotori_mobile_ffi.dylib",
  linux: "libdotori_mobile_ffi.so",
  win32: "dotori_mobile_ffi.dll",
};

const library = LIBRARIES[process.platform];
if (library === undefined) {
  process.stderr.write(`no Rust library name for ${process.platform}\n`);
  process.exit(1);
}

const metadata: unknown = await $`cargo metadata --format-version 1 --no-deps`
  .cwd(repo)
  .json();
const target =
  typeof metadata === "object" &&
  metadata !== null &&
  "target_directory" in metadata &&
  typeof metadata.target_directory === "string"
    ? metadata.target_directory
    : null;
if (target === null) {
  process.stderr.write("cargo metadata names no target directory\n");
  process.exit(1);
}

await $`cargo build --package dotori-mobile-ffi --lib --example pc`.cwd(repo);
await ubrn(
  [
    "generate",
    "napi",
    "bindings",
    "--library",
    `${target}/debug/${library}`,
    "--ts-dir",
    `${mobile}ffi`,
    "--lib-absolute",
    "--no-format",
  ],
  repo,
);
await Bun.write(
  `${mobile}ffi/pc.ts`,
  `export const PC = ${JSON.stringify(`${target}/debug/examples/pc${process.platform === "win32" ? ".exe" : ""}`)};\n`,
);

const link = `${mobile}link/`;
await ubrn(
  [
    "generate",
    "jsi",
    "bindings",
    "--library",
    `${target}/debug/${library}`,
    "--ts-dir",
    `${link}src/generated`,
    "--cpp-dir",
    `${link}cpp/generated`,
    "--no-format",
  ],
  repo,
);
await ubrn(
  [
    "generate",
    "jsi",
    "turbo-module",
    "--config",
    "ubrn.config.yaml",
    "dotori_mobile_ffi",
  ],
  link,
);
