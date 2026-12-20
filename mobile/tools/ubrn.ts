import { $ } from "bun";
import { fileURLToPath } from "node:url";

const PACKAGE = new URL(
  "../node_modules/uniffi-bindgen-react-native/",
  import.meta.url,
);
const MANIFEST = fileURLToPath(new URL("crates/ubrn_cli/Cargo.toml", PACKAGE));
const LOCK = fileURLToPath(new URL("ubrn.Cargo.lock", import.meta.url));

export async function ubrn(args: readonly string[]) {
  await Bun.write(
    fileURLToPath(new URL("Cargo.lock", PACKAGE)),
    Bun.file(LOCK),
  );
  return $`cargo run --quiet --locked --manifest-path ${MANIFEST} -- ${args}`;
}
