import { $ } from "bun";
import { copyFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const PACKAGE = new URL(
  "../node_modules/uniffi-bindgen-react-native/",
  import.meta.url,
);
const MANIFEST = fileURLToPath(new URL("crates/ubrn_cli/Cargo.toml", PACKAGE));
const LOCK = fileURLToPath(new URL("ubrn.Cargo.lock", import.meta.url));
const TARGET = join(
  process.env["CARGO_TARGET_DIR"] ??
    fileURLToPath(new URL("../../target/", import.meta.url)),
  "ubrn-cli",
);

export function ubrn(args: readonly string[]) {
  copyFileSync(LOCK, fileURLToPath(new URL("Cargo.lock", PACKAGE)));
  return $`cargo run --quiet --locked --manifest-path ${MANIFEST} --target-dir ${TARGET} -- ${args}`;
}
