import { $ } from "bun";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const guards = fileURLToPath(new URL("../../guards/", import.meta.url));

const ALLOWED_FIELDS = new Set([
  "name",
  "private",
  "main",
  "workspaces",
  "dependencies",
  "devDependencies",
]);

type Manifest = { readonly [field: string]: unknown };

const WORKSPACES = ["link"];

function listed(text: string): Set<string> {
  return new Set(
    text
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line !== ""),
  );
}

function names(section: unknown): string[] {
  return typeof section === "object" && section !== null
    ? Object.keys(section)
    : [];
}

export function manifestProblems(
  manifest: Manifest,
  allowedDeps: string,
): string[] {
  const allowed = listed(allowedDeps);
  const fields = Object.keys(manifest)
    .filter((field) => !ALLOWED_FIELDS.has(field))
    .map((field) =>
      field === "scripts"
        ? "package.json has scripts: tasks live in mise.toml, and a script named fmt or check would replace `bun fmt` or `bun check`"
        : `package.json has the field \`${field}\`, which is not one of ${[...ALLOWED_FIELDS].join(", ")}`,
    );
  const deps = [
    ...names(manifest["dependencies"]),
    ...names(manifest["devDependencies"]),
  ]
    .filter((name) => !allowed.has(name))
    .map((name) => `${name} is not listed in guards/mobile-deps.txt`);
  const workspaces = manifest["workspaces"];
  const strayWorkspaces =
    workspaces === undefined ||
    JSON.stringify(workspaces) === JSON.stringify(WORKSPACES)
      ? []
      : [
          `package.json names the workspaces ${JSON.stringify(workspaces)}: the only one is the Rust link's turbo module, ${JSON.stringify(WORKSPACES)}`,
        ];
  return [...fields, ...deps, ...strayWorkspaces];
}

export function strayEntries(
  paths: readonly string[],
  allowedEntries: string,
): string[] {
  const allowed = listed(allowedEntries);
  const entries = new Set(paths.map((path) => path.split("/")[0] ?? path));
  return [...entries]
    .filter((entry) => !allowed.has(entry))
    .map(
      (entry) => `mobile/${entry} is not listed in guards/mobile-entries.txt`,
    );
}

const BUILT_FOLDERS: ReadonlySet<string> = new Set(["link"]);

const NATIVE_FOLDERS: ReadonlySet<string> = new Set(["modules", "plugins"]);

const UBRN_LOCK = "tools/ubrn.Cargo.lock";

const NATIVE_SOURCE =
  /(\.(kt|swift|gradle|xml|plist|pbxproj)|\/expo-module\.config\.json)$/;

function native(path: string): boolean {
  return (
    NATIVE_FOLDERS.has(path.split("/")[0] ?? "") && NATIVE_SOURCE.test(path)
  );
}

export function foreignSources(paths: readonly string[]): string[] {
  return paths
    .filter((path) => path.includes("/"))
    .filter((path) => !BUILT_FOLDERS.has(path.split("/")[0] ?? ""))
    .filter((path) => !/\.tsx?$/.test(path))
    .filter((path) => !native(path))
    .filter((path) => path !== UBRN_LOCK)
    .map(
      (path) =>
        `mobile/${path} is not TypeScript: the guards, the type checker and the compiler check read only .ts and .tsx`,
    );
}

export function ubrnLockProblems(bunLock: string, cargoLock: string): string[] {
  const installed =
    /"uniffi-bindgen-react-native": \["uniffi-bindgen-react-native@([^"]+)"/.exec(
      bunLock,
    )?.[1];
  const locked =
    /\[\[package\]\]\r?\nname = "uniffi-bindgen-react-native"\r?\nversion = "([^"]+)"/.exec(
      cargoLock,
    )?.[1];
  return installed !== undefined && installed === locked
    ? []
    : [
        `mobile/${UBRN_LOCK} locks the binding generator at ${locked ?? "no version"}, but bun.lock installs ${installed ?? "none"}: generate the lock again from that version's crates`,
      ];
}

if (import.meta.main) {
  const manifest: Manifest = await Bun.file(`${root}package.json`).json();
  const tracked = (
    await $`git ls-files --cached --others --exclude-standard`.cwd(root).text()
  )
    .split("\n")
    .filter((path) => path !== "");
  const problems = [
    ...manifestProblems(
      manifest,
      await Bun.file(`${guards}mobile-deps.txt`).text(),
    ),
    ...strayEntries(
      tracked,
      await Bun.file(`${guards}mobile-entries.txt`).text(),
    ),
    ...foreignSources(tracked),
    ...ubrnLockProblems(
      await Bun.file(`${root}bun.lock`).text(),
      await Bun.file(`${root}${UBRN_LOCK}`).text(),
    ),
  ];
  for (const problem of problems) {
    process.stderr.write(`${problem}\n`);
  }
  process.exit(problems.length === 0 ? 0 : 1);
}
