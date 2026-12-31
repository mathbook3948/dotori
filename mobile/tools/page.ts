import { $ } from "bun";
import { chmod, cp, mkdir, readdir, rename, rm } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { tokens } from "../src/theme.gen";
import { FACES, FONTS } from "./faces";

const TARGET = "wasm32-unknown-unknown";
const STAMP = "made-from.txt";
const PACKED = "**/*.{js,css,wasm,ttf,json,html}";

const root = fileURLToPath(new URL("..", import.meta.url));
const repo = fileURLToPath(new URL("../..", import.meta.url));

const START = `import start, * as rust from "./rust.js";

await start({ module_or_path: new URL("./rust_bg.wasm", import.meta.url) });
globalThis.dotoriRust = rust;
const app = document.createElement("script");
app.src = document.querySelector("meta[name=dotori-app]").content;
document.body.append(app);
`;

const { light, dark } = tokens.colors.acorn;

const TOUCH_ICON = 180;
const INSTALLED_ICONS = [192, 512];

const iconAt = (side: number) => `icon-${side}.png`;

const MANIFEST = {
  id: "/",
  name: "dotori",
  short_name: "dotori",
  start_url: "/",
  scope: "/",
  display: "standalone",
  background_color: light.canvas,
  theme_color: light.canvas,
  icons: INSTALLED_ICONS.flatMap((side) =>
    ["any", "maskable"].map((purpose) => ({
      src: `/${iconAt(side)}`,
      sizes: `${side}x${side}`,
      type: "image/png",
      purpose,
    })),
  ),
};

const LOOKS = [
  '<link rel="icon" type="image/svg+xml" href="/icon.svg">',
  `<link rel="apple-touch-icon" href="/${iconAt(TOUCH_ICON)}">`,
  '<link rel="manifest" href="/app.webmanifest">',
  '<meta name="mobile-web-app-capable" content="yes">',
  '<meta name="apple-mobile-web-app-capable" content="yes">',
  '<meta name="apple-mobile-web-app-title" content="dotori">',
  `<meta name="theme-color" media="(prefers-color-scheme: light)" content="${light.canvas}">`,
  `<meta name="theme-color" media="(prefers-color-scheme: dark)" content="${dark.canvas}">`,
].join("");

const APP = /<script src="([^"]+)" defer><\/script>/;

export function pageOf(html: string): string {
  const app = APP.exec(html)?.[1];
  if (app === undefined) {
    throw new Error("the web export names no script to start");
  }
  return html
    .replace(APP, "")
    .replace(
      "</head>",
      `${LOOKS}<meta name="dotori-app" content="${app}"><link rel="stylesheet" href="/fonts.css"><script type="module" src="/start.js"></script></head>`,
    );
}

async function target(): Promise<string> {
  const metadata: unknown = await $`cargo metadata --format-version 1 --no-deps`
    .cwd(repo)
    .json();
  if (
    typeof metadata !== "object" ||
    metadata === null ||
    !("target_directory" in metadata) ||
    typeof metadata.target_directory !== "string"
  ) {
    throw new Error("cargo metadata names no target directory");
  }
  return metadata.target_directory;
}

const BINDGEN = /^wasm-bindgen = "=([^"]+)"$/m;

export function bindgenOf(manifest: string): string {
  const version = BINDGEN.exec(manifest)?.[1];
  if (version === undefined) {
    throw new Error("crates/web-ffi pins no version of wasm-bindgen");
  }
  return version;
}

async function bindgen(built: string): Promise<string> {
  const version = bindgenOf(
    await Bun.file(`${repo}crates/web-ffi/Cargo.toml`).text(),
  );
  const tools = `${built}/tools/wasm-bindgen-${version}`;
  const program = `${tools}/bin/wasm-bindgen${process.platform === "win32" ? ".exe" : ""}`;
  if ((await $`${program} --version`.nothrow().quiet()).exitCode !== 0) {
    await $`cargo install wasm-bindgen-cli --version ${version} --locked --root ${tools}`;
  }
  return program;
}

async function buildRust(built: string): Promise<string> {
  await $`rustup target add ${TARGET}`.cwd(repo).quiet();
  await $`cargo build --release --locked --package dotori-web-ffi --lib --target ${TARGET}`.cwd(
    repo,
  );
  return `${built}/${TARGET}/release/dotori_web_ffi.wasm`;
}

const DRAWN_FROM = [
  "mobile",
  "crates/app/fonts",
  "crates/app/icons",
  ".github/assets/logo.svg",
];

async function madeFrom(wasm: string): Promise<string> {
  const listed =
    await $`git ls-files --cached --others --exclude-standard -z -- ${DRAWN_FROM}`
      .cwd(repo)
      .text();
  const hash = new Bun.CryptoHasher("sha256");
  hash.update(await Bun.file(wasm).bytes());
  for (const path of listed.split("\0").filter((path) => path !== "")) {
    const file = Bun.file(`${repo}${path}`);
    hash.update(`\0${path}\0`);
    hash.update((await file.exists()) ? await file.bytes() : "");
  }
  return hash.digest("hex");
}

const PACKAGE = /^.*node_modules\/(?:@[^/]+\/)?[^/]+/;
const LICENSE = /^(licen[cs]e|notice)/i;

export function packagesIn(sources: readonly unknown[]): readonly string[] {
  const found = sources
    .filter((source) => typeof source === "string")
    .flatMap((source) => PACKAGE.exec(source.replaceAll("\\", "/"))?.[0] ?? []);
  return [...new Set(found)].toSorted();
}

export function sourcesOf(map: unknown): readonly unknown[] {
  if (typeof map !== "object" || map === null) {
    return [];
  }
  const sources: unknown = Reflect.get(map, "sources");
  const sections: unknown = Reflect.get(map, "sections");
  return [
    ...(Array.isArray(sources) ? sources : []),
    ...(Array.isArray(sections)
      ? sections.flatMap((section: unknown) =>
          typeof section === "object" && section !== null
            ? sourcesOf(Reflect.get(section, "map"))
            : [],
        )
      : []),
  ];
}

async function licenseOf(folder: string): Promise<string> {
  const manifest: unknown = await Bun.file(`${folder}/package.json`).json();
  const said = (field: string): string => {
    const value: unknown =
      typeof manifest === "object" && manifest !== null
        ? Reflect.get(manifest, field)
        : null;
    return typeof value === "string" ? value : "";
  };
  const files = (await readdir(folder)).filter((name) => LICENSE.test(name));
  const texts = await Promise.all(
    files.map((name) => Bun.file(`${folder}/${name}`).text()),
  );
  return [`${said("name")} ${said("version")} (${said("license")})`, ...texts]
    .map((text) => text.trim())
    .join("\n\n");
}

async function writeLicenses(page: string): Promise<void> {
  const packages = new Set<string>();
  for await (const path of new Bun.Glob("**/*.map").scan(page)) {
    const map: unknown = await Bun.file(`${page}/${path}`).json();
    for (const name of packagesIn(sourcesOf(map))) {
      packages.add(name);
    }
    await rm(`${page}/${path}`);
  }
  if (packages.size === 0) {
    throw new Error("the web export names no package it is built from");
  }
  const licenses = await Promise.all(
    [...packages].map((name) =>
      licenseOf(
        name.startsWith("/node_modules") ? `${root}${name.slice(1)}` : name,
      ),
    ),
  );
  await Bun.write(
    `${page}/THIRD-PARTY-NOTICES.txt`,
    `${licenses.join(`\n\n${"-".repeat(72)}\n\n`)}\n`,
  );
}

async function draw(page: string, wasm: string, bind: string): Promise<void> {
  await rm(page, { recursive: true, force: true });
  await $`bunx expo export --platform web --source-maps --output-dir ${page}`
    .cwd(root)
    .env({
      ...process.env,
      DOTORI_SAMPLED: "",
      CI: "1",
      EXPO_OFFLINE: "1",
      EXPO_NO_TELEMETRY: "1",
    })
    .quiet();
  await writeLicenses(page);
  await $`${bind} --target web --no-typescript --out-name rust --out-dir ${page} ${wasm}`;
  await mkdir(`${page}/fonts`);
  for (const { file } of FACES) {
    await cp(`${FONTS}${file}`, `${page}/fonts/${file}`);
    await chmod(`${page}/fonts/${file}`, 0o644);
  }
  await Bun.write(
    `${page}/fonts.css`,
    FACES.map(({ rule }) => rule).join("\n"),
  );
  await cp(`${repo}.github/assets/logo.svg`, `${page}/icon.svg`);
  for (const side of [TOUCH_ICON, ...INSTALLED_ICONS]) {
    await cp(
      `${repo}crates/app/icons/page-${side}.png`,
      `${page}/${iconAt(side)}`,
    );
  }
  await Bun.write(`${page}/app.webmanifest`, JSON.stringify(MANIFEST));
  await Bun.write(`${page}/start.js`, START);
  const index = Bun.file(`${page}/index.html`);
  await Bun.write(index, pageOf(await index.text()));
  for await (const path of new Bun.Glob(PACKED).scan(page)) {
    const bytes = await Bun.file(`${page}/${path}`).bytes();
    await Bun.write(`${page}/${path}.gz`, Bun.gzipSync(bytes, { level: 9 }));
  }
}

export async function buildPage(page: string): Promise<void> {
  const built = await target();
  const wasm = await buildRust(built);
  const from = await madeFrom(wasm);
  const stamp = Bun.file(`${page}/${STAMP}`);
  if ((await stamp.exists()) && (await stamp.text()) === from) {
    return;
  }
  const next = `${page}.next`;
  await draw(next, wasm, await bindgen(built));
  await Bun.write(`${next}/${STAMP}`, from);
  await rm(page, { recursive: true, force: true });
  await rename(next, page);
}

if (import.meta.main) {
  await buildPage(Bun.argv[2] ?? `${root}dist-page`);
}
