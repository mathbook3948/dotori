import { $ } from "bun";

const repo = new URL("../..", import.meta.url).pathname;
const mobile = new URL("..", import.meta.url).pathname;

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

await $`cargo build --package dotori-mobile-ffi --lib --example pc`.cwd(repo);
await $`${mobile}node_modules/.bin/ubrn generate napi bindings --library ${repo}target/debug/${library} --ts-dir ${mobile}ffi --lib-absolute --no-format`.cwd(
  repo,
);
