import { $ } from "bun";
import { fileURLToPath } from "node:url";

const MANIFEST = fileURLToPath(
  new URL(
    "../node_modules/uniffi-bindgen-react-native/crates/ubrn_cli/Cargo.toml",
    import.meta.url,
  ),
);

export function ubrn(args: readonly string[]) {
  return $`cargo run --quiet --manifest-path ${MANIFEST} -- ${args}`;
}
