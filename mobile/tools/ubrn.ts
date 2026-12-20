import { $ } from "bun";
import { copyFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const PACKAGE = new URL(
  "../node_modules/uniffi-bindgen-react-native/",
  import.meta.url,
);
const MANIFEST = fileURLToPath(new URL("crates/ubrn_cli/Cargo.toml", PACKAGE));
const LOCK = fileURLToPath(new URL("ubrn.Cargo.lock", import.meta.url));

export function ubrn(args: readonly string[]) {
  copyFileSync(LOCK, fileURLToPath(new URL("Cargo.lock", PACKAGE)));
  return $`cargo run --quiet --locked --manifest-path ${MANIFEST} -- ${args}`;
}
