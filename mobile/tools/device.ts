import { $ } from "bun";
import { ubrn } from "./ubrn";
import { moved, shade, turnedDark } from "./shade";
import {
  SAMPLE_CODE_ASK,
  SAMPLE_QUOTE_ASK,
  SAMPLE_WRAP_ASK,
} from "../src/link/sample";
import { parseArgs } from "node:util";
import { fileURLToPath } from "node:url";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const mobile = fileURLToPath(new URL("..", import.meta.url));
const link = `${mobile}link/`;
const expo = `${mobile}node_modules/expo/bin/cli`;
const gradle =
  process.platform === "win32" ? ["cmd", "/c", "gradlew.bat"] : ["./gradlew"];

const ANDROID_ABI = "arm64-v8a";
const IOS_TARGET = "aarch64-apple-ios-sim";
const IOS_ARCH = "arm64";
const IOS_BUILT = `${mobile}ios/build/`;
const IOS_APP = `${IOS_BUILT}Build/Products/Debug-iphonesimulator/dotori.app`;
const IOS_PHONE = "iPhone 17 Pro";
const IOS_ID = "io.github.mathbook3948.dotori";
const BUNDLER = "http://localhost:8081";
const BUNDLER_TRIES = 180;
const SAMPLE_TALK = ["샘플", "샘플", "샘플", "샘플", "캐릭터 샘플"];
const WRAP_TALK = [
  "오늘 저녁에는 동네 공원을 한 바퀴 걷고 돌아와서 따뜻한 차를 마시려고 해",
  SAMPLE_WRAP_ASK,
];
const LONG_RECORD = 2000;
const SETTLE_FIRST_MS = 10_000;
const SETTLE_TALK_MS = 6_000;
const SETTLE_PAGE_MS = 4_000;
const SETTLE_RESIZE_MS = 4_000;
const DROPS_MS = 4_000;
const GROWS = 40;
const CHANNEL_RECORD = 60;
const HOPS_MS = 3_000;
const FILM_MS = 12_000;
const FILM_HANDS = 4;
const FILM_APART_MS = 60;
const FILM_WIDE = 60;
const FILM_TALL = 130;
const FILM_KEEPS = 60;
const FILM_SIDE = 560;
const FILM_QUALITY = 50;
const SHADE_SIDE = 16;
const DARK_TRIES = 120;
const DARK_EVERY_MS = 250;
const BUNDLED = "iOS Bundled";
const FAILED = " ERROR ";
const BUNDLE_EVERY_MS = 200;
const BUNDLE_TRIES = 3000;
const LOGGED_SIDE = 1200;
const LOGGED_QUALITY = 70;
const IOS_PAGES = [
  { name: "settings", route: "/settings", pc: "" },
  {
    name: "language",
    route: "/settings?choosing=general:language",
    pc: "",
  },
  { name: "about", route: "/about", pc: "" },
  { name: "instructions", route: "/setting?part=instructions", pc: "" },
  { name: "model", route: "/setting?part=model", pc: "" },
  {
    name: "model-choice",
    route: "/setting?part=model&choosing=chat_model",
    pc: "",
  },
  { name: "connectors", route: "/setting?part=connectors", pc: "" },
  { name: "vault", route: "/setting?part=vault", pc: "" },
  { name: "bare-settings", route: "/settings", pc: "&bare=1" },
  { name: "bare-vault", route: "/setting?part=vault", pc: "&bare=1" },
  { name: "bare-memory", route: "/memory", pc: "&bare=1" },
  { name: "waiting", route: "/settings", pc: "&quiet=1" },
  { name: "away", route: "/settings", pc: "&away=1" },
  { name: "relanguage", route: "/settings", pc: "&later=en" },
  { name: "usage", route: "/usage", pc: "" },
  { name: "skills", route: "/skills", pc: "" },
  { name: "find", route: "/find", pc: "" },
  { name: "confirm", route: "/fact?id=f0&asking=1", pc: "&fact=f0" },
] as const;
const IOS_TEXT = "large";
const IOS_BIG_TEXT = "accessibility-extra-large";
const IOS_LARGER_TEXT = "extra-large";

type Shot = {
  readonly name: string;
  readonly asked: string;
  readonly text: string;
  readonly settle: number;
  readonly resized?: string;
  readonly languages?: string;
  readonly films?: boolean;
};

const { positionals } = parseArgs({
  args: Bun.argv.slice(2),
  allowPositionals: true,
});
const platform = positionals[0];

if (platform === "android") {
  await ubrn(
    [
      "build",
      "android",
      "--config",
      "ubrn.config.yaml",
      "--targets",
      ANDROID_ABI,
      "--and-generate",
    ],
    link,
  );
  await $`${process.execPath} ${expo} prebuild --platform android --no-install --clean`
    .cwd(mobile)
    .env({ ...process.env, EXPO_OFFLINE: "1", CI: "1" });
  await $`${gradle} assembleDebug --build-cache -PreactNativeArchitectures=${ANDROID_ABI}`.cwd(
    `${mobile}android`,
  );
} else if (platform === "ios") {
  await ubrn(
    [
      "build",
      "ios",
      "--config",
      "ubrn.config.yaml",
      "--targets",
      IOS_TARGET,
      "--and-generate",
    ],
    link,
  );
  await $`${process.execPath} ${expo} prebuild --platform ios --no-install --clean`
    .cwd(mobile)
    .env({ ...process.env, EXPO_OFFLINE: "1", CI: "1" });
  await $`pod install`.cwd(`${mobile}ios`);
  await $`xcodebuild -workspace ios/dotori.xcworkspace -scheme dotori -configuration Debug -sdk iphonesimulator -destination generic/platform=iOS\ Simulator ARCHS=${IOS_ARCH} CODE_SIGN_IDENTITY=- CODE_SIGNING_ALLOWED=YES -derivedDataPath ${IOS_BUILT} build`.cwd(
    mobile,
  );
} else if (platform === "ios-boot") {
  await $`xcrun simctl boot ${await phone()}`.nothrow();
} else if (platform === "ios-shot") {
  await iosShot();
} else {
  process.stderr.write(
    "usage: bun tools/device.ts android|ios|ios-boot|ios-shot\n",
  );
  process.exit(1);
}

type Simulators = {
  readonly devices: Readonly<
    Record<string, readonly { readonly udid: string; readonly name: string }[]>
  >;
};

async function phone(): Promise<string> {
  const listed: Simulators =
    await $`xcrun simctl list devices available --json`.json();
  const found = Object.entries(listed.devices)
    .filter(([runtime]) => runtime.includes("iOS-26"))
    .flatMap(([, devices]) => devices)
    .find((device) => device.name === IOS_PHONE);
  if (found === undefined) {
    throw new Error(`no ${IOS_PHONE} simulator on iOS 26`);
  }
  return found.udid;
}

async function bundlerUp(): Promise<void> {
  for (let tries = 0; tries < BUNDLER_TRIES; tries += 1) {
    const answer = await fetch(`${BUNDLER}/status`).catch(() => null);
    if (answer?.ok === true) {
      return;
    }
    await Bun.sleep(1000);
  }
  throw new Error(`the bundler did not answer at ${BUNDLER}`);
}

type Bundled = {
  readonly count: number;
  readonly failures: number;
  readonly past: (count: number) => Promise<void>;
};

function bundled(out: ReadableStream<Uint8Array>): Bundled {
  const seen = { count: 0, failures: 0 };
  void (async () => {
    const words = new TextDecoder();
    for await (const piece of out) {
      const text = words.decode(piece, { stream: true });
      process.stdout.write(text);
      seen.count += text.split(BUNDLED).length - 1;
      seen.failures += text.split(FAILED).length - 1;
    }
  })();
  return {
    get count() {
      return seen.count;
    },
    get failures() {
      return seen.failures;
    },
    async past(count) {
      for (let tries = 0; tries < BUNDLE_TRIES; tries += 1) {
        if (seen.count > count) {
          return;
        }
        await Bun.sleep(BUNDLE_EVERY_MS);
      }
      throw new Error("the app never took its bundle");
    },
  };
}

async function logShot(name: string): Promise<void> {
  const shot = `${mobile}shots/${name}`;
  await $`sips -Z ${LOGGED_SIDE} -s format jpeg -s formatOptions ${LOGGED_QUALITY} ${shot}.png --out ${shot}.jpg`.quiet();
  const logged = Buffer.from(await Bun.file(`${shot}.jpg`).arrayBuffer());
  process.stdout.write(`shot ${name} ${logged.toString("base64")}\n`);
}

async function taken(udid: string, name: string): Promise<void> {
  const shot = `${mobile}shots/${name}`;
  await $`xcrun simctl io ${udid} screenshot ${shot}.png`;
  await logShot(name);
}

type Take = { readonly at: number; readonly png: string };

async function filmed(
  udid: string,
  name: string,
  scratch: string,
): Promise<void> {
  const started = Date.now();
  const takes: Take[] = [];
  async function hand(waits: number) {
    await Bun.sleep(waits);
    while (Date.now() - started < FILM_MS) {
      const at = Date.now() - started;
      const png = `${scratch}/${name}-${String(at)}.png`;
      const took = await $`xcrun simctl io ${udid} screenshot ${png}`
        .quiet()
        .nothrow();
      if (took.exitCode === 0) {
        takes.push({ at, png });
      }
    }
  }
  await Promise.all(
    Array.from({ length: FILM_HANDS }, (_, nth) => hand(nth * FILM_APART_MS)),
  );
  takes.sort((one, other) => one.at - other.at);
  const small = `${scratch}/film.bmp`;
  let before: Uint8Array | null = null;
  let kept = 0;
  for (const { at, png } of takes) {
    await $`sips -z ${FILM_TALL} ${FILM_WIDE} -s format bmp ${png} --out ${small}`.quiet();
    const now = new Uint8Array(await Bun.file(small).arrayBuffer());
    if (kept < FILM_KEEPS && (before === null || moved(before, now))) {
      const shot = `${mobile}shots/ios-${name}-${String(at).padStart(5, "0")}`;
      await $`sips -Z ${FILM_SIDE} -s format jpeg -s formatOptions ${FILM_QUALITY} ${png} --out ${shot}.jpg`.quiet();
      const logged = Buffer.from(await Bun.file(`${shot}.jpg`).arrayBuffer());
      process.stdout.write(
        `shot ios-${name}-${String(at).padStart(5, "0")} ${logged.toString("base64")}\n`,
      );
      before = now;
      kept += 1;
    }
  }
  process.stdout.write(
    `film ios-${name} took ${String(takes.length)} kept ${String(kept)}\n`,
  );
}

async function shadeOf(png: string, scratch: string): Promise<number> {
  const small = `${scratch}/small.bmp`;
  await $`sips -z ${SHADE_SIDE} ${SHADE_SIDE} -s format bmp ${png} --out ${small}`.quiet();
  return shade(new Uint8Array(await Bun.file(small).arrayBuffer()));
}

async function dark(
  udid: string,
  name: string,
  scratch: string,
): Promise<void> {
  const light = await shadeOf(`${mobile}shots/ios-${name}-light.png`, scratch);
  const darkName = `ios-${name}-dark`;
  const seen = `${mobile}shots/${darkName}.png`;
  await $`xcrun simctl ui ${udid} appearance dark`;
  let earlier = light;
  for (let tries = 0; tries < DARK_TRIES; tries += 1) {
    await $`xcrun simctl io ${udid} screenshot ${seen}`.quiet();
    const now = await shadeOf(seen, scratch);
    if (turnedDark(light, earlier, now)) {
      await logShot(darkName);
      return;
    }
    earlier = now;
    await Bun.sleep(DARK_EVERY_MS);
  }
  throw new Error(
    `${name} never turned dark: its shade stayed ${String(earlier)}, and it was ${String(light)} in light`,
  );
}

async function iosShot(): Promise<void> {
  await $`mkdir -p ${mobile}shots`;
  const udid = await phone();
  await $`xcrun simctl boot ${udid}`.nothrow();
  await $`xcrun simctl bootstatus ${udid} -b`;
  await $`xcrun simctl install ${udid} ${IOS_APP}`;
  const bundler = Bun.spawn(
    [process.execPath, expo, "start", "--port", "8081"],
    {
      cwd: mobile,
      env: { ...process.env, CI: "1", EXPO_OFFLINE: "1" },
      stdout: "pipe",
      stderr: "inherit",
    },
  );
  const built = bundled(bundler.stdout);
  await bundlerUp();
  const talk = SAMPLE_TALK.map((words) => `&say=${encodeURIComponent(words)}`);
  const saying = (said: readonly string[]) =>
    said.map((words) => `&say=${encodeURIComponent(words)}`).join("");
  const shots: readonly Shot[] = [
    {
      name: "chat",
      asked: talk.join(""),
      text: IOS_TEXT,
      settle: SETTLE_FIRST_MS,
    },
    {
      name: "wrap",
      asked: saying(WRAP_TALK),
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
    },
    {
      name: "code",
      asked: saying([SAMPLE_CODE_ASK]),
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
    },
    {
      name: "quotes",
      asked: saying([SAMPLE_QUOTE_ASK]),
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
    },
    {
      name: "places",
      asked: `${talk.join("")}&places=1`,
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
    },
    {
      name: "long",
      asked: `&backlog=${String(LONG_RECORD)}`,
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
    },
    {
      name: "again",
      asked: `&backlog=${String(LONG_RECORD)}&drops=${String(DROPS_MS)}&grows=${String(GROWS)}`,
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
      films: true,
    },
    {
      name: "hops",
      asked: `&backlog=${String(LONG_RECORD)}&channels=${String(CHANNEL_RECORD)}&hops=${String(HOPS_MS)}`,
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
      films: true,
    },
    {
      name: "kept",
      asked: `&keeps=${String(CHANNEL_RECORD)}&away=1`,
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
      films: true,
    },
    {
      name: "device-ko",
      asked: "&silent=1",
      languages: "(ko)",
      text: IOS_TEXT,
      settle: SETTLE_PAGE_MS,
    },
    {
      name: "wrap-big",
      asked: saying(WRAP_TALK),
      text: IOS_LARGER_TEXT,
      settle: SETTLE_TALK_MS,
    },
    {
      name: "wrap-grew",
      asked: saying(WRAP_TALK),
      text: IOS_TEXT,
      settle: SETTLE_TALK_MS,
      resized: IOS_LARGER_TEXT,
    },
    ...IOS_PAGES.map(({ name, route, pc }) => ({
      name,
      asked: `&route=${encodeURIComponent(route)}${pc}`,
      text: IOS_TEXT,
      settle: SETTLE_PAGE_MS,
    })),
    {
      name: "usage-big-text",
      asked: `&route=${encodeURIComponent("/usage")}`,
      text: IOS_BIG_TEXT,
      settle: SETTLE_PAGE_MS,
    },
    {
      name: "settings-big-text",
      asked: `&route=${encodeURIComponent("/settings")}`,
      text: IOS_BIG_TEXT,
      settle: SETTLE_PAGE_MS,
    },
  ];
  const scratch = await mkdtemp(join(tmpdir(), "dotori-shade-"));
  let sized: string | null = null;
  try {
    for (const {
      name,
      asked,
      text,
      settle,
      languages,
      resized,
      films,
    } of shots) {
      await $`xcrun simctl terminate ${udid} ${IOS_ID}`.nothrow();
      if (text !== sized) {
        await $`xcrun simctl ui ${udid} content_size ${text}`;
        sized = text;
      }
      await $`xcrun simctl ui ${udid} appearance light`;
      const before = built.count;
      const url = `dotori://?sample=1${asked}`;
      if (languages === undefined) {
        await $`xcrun simctl launch ${udid} ${IOS_ID} -dotoriSample ${url}`;
      } else {
        await $`xcrun simctl keychain ${udid} reset`;
        await $`xcrun simctl launch ${udid} ${IOS_ID} -dotoriSample ${url} -AppleLanguages ${languages}`;
      }
      await built.past(before);
      if (films === true) {
        await filmed(udid, name, scratch);
        continue;
      }
      await Bun.sleep(settle);
      if (resized !== undefined) {
        await $`xcrun simctl ui ${udid} content_size ${resized}`;
        sized = resized;
        await Bun.sleep(SETTLE_RESIZE_MS);
      }
      await taken(udid, `ios-${name}-light`);
      await dark(udid, name, scratch);
    }
  } finally {
    await rm(scratch, { recursive: true, force: true });
    if (sized !== IOS_TEXT) {
      await $`xcrun simctl ui ${udid} content_size ${IOS_TEXT}`;
    }
  }
  bundler.kill();
  if (built.failures > 0) {
    throw new Error(`the app logged ${built.failures} errors on the simulator`);
  }
}
