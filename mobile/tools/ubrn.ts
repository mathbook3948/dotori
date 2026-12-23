import { $ } from "bun";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { basename, dirname, join } from "node:path";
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
const KEPT = join(TARGET, "kept");
const BUILT_FROM = join(KEPT, "from");

export function builtFrom(
  place: string,
  manifest: string,
  lock: string,
): string {
  return new Bun.CryptoHasher("sha256")
    .update(JSON.stringify([place, manifest, lock]))
    .digest("hex");
}

export function programIn(messages: string): string | null {
  for (const line of messages.split("\n")) {
    if (!line.startsWith("{")) continue;
    const message: unknown = JSON.parse(line);
    if (
      typeof message === "object" &&
      message !== null &&
      "reason" in message &&
      message.reason === "compiler-artifact" &&
      "executable" in message &&
      typeof message.executable === "string"
    ) {
      return message.executable;
    }
  }
  return null;
}

async function program(): Promise<string> {
  const from = builtFrom(
    MANIFEST,
    readFileSync(MANIFEST, "utf8"),
    readFileSync(LOCK, "utf8"),
  );
  if (existsSync(BUILT_FROM)) {
    const [was, name] = readFileSync(BUILT_FROM, "utf8").split("\n");
    if (was === from && name !== undefined && existsSync(join(KEPT, name))) {
      return join(KEPT, name);
    }
  }
  copyFileSync(LOCK, fileURLToPath(new URL("Cargo.lock", PACKAGE)));
  const messages =
    await $`cargo build --quiet --locked --message-format json-render-diagnostics --manifest-path ${MANIFEST} --target-dir ${TARGET}`
      .env({ ...process.env, CARGO_PROFILE_DEV_DEBUG: "false" })
      .text();
  const made = programIn(messages);
  if (made === null) {
    throw new Error("cargo built the binding generator but named no program");
  }
  const kept = join(KEPT, basename(made));
  mkdirSync(KEPT, { recursive: true });
  copyFileSync(made, kept);
  writeFileSync(BUILT_FROM, `${from}\n${basename(made)}`);
  return kept;
}

export async function ubrn(args: readonly string[], cwd: string) {
  await $`${await program()} ${args}`
    .cwd(cwd)
    .env({ ...process.env, CARGO_MANIFEST_DIR: dirname(MANIFEST) });
}
