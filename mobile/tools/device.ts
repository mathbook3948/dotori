import { $ } from "bun";
import { ubrn } from "./ubrn";
import { SAMPLE_WRAP_ASK } from "../src/link/sample";
import { parseArgs } from "node:util";
import { fileURLToPath } from "node:url";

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
const SETTLE_MS = 10_000;
const BUNDLED = "iOS Bundled";
const FAILED = " ERROR ";
const BUNDLE_TRIES = 600;
const LOGGED_SIDE = 1200;
const LOGGED_QUALITY = 70;
const SCHEMES = ["light", "dark"] as const;
const IOS_PAGES = [
  { name: "settings", route: "/settings", pc: "" },
  { name: "general", route: "/setting?part=general", pc: "" },
  { name: "model", route: "/setting?part=model", pc: "" },
  { name: "connectors", route: "/setting?part=connectors", pc: "" },
  { name: "about", route: "/setting?part=about", pc: "" },
  { name: "bare-general", route: "/setting?part=general", pc: "&bare=1" },
  { name: "bare-vault", route: "/setting?part=vault", pc: "&bare=1" },
  { name: "waiting", route: "/setting?part=general", pc: "&quiet=1" },
  { name: "away", route: "/setting?part=general", pc: "&away=1" },
  { name: "relanguage", route: "/setting?part=general", pc: "&later=en" },
  { name: "usage", route: "/usage", pc: "" },
] as const;
const IOS_TEXT = "large";
const IOS_BIG_TEXT = "accessibility-extra-large";
const IOS_LARGER_TEXT = "extra-large";

type Shot = {
  readonly name: string;
  readonly asked: string;
  readonly text: string;
  readonly resized?: string;
  readonly languages?: string;
};

const { positionals } = parseArgs({
  args: Bun.argv.slice(2),
  allowPositionals: true,
});
const platform = positionals[0];

if (platform === "android") {
  await ubrn([
    "build",
    "android",
    "--config",
    "ubrn.config.yaml",
    "--targets",
    ANDROID_ABI,
    "--and-generate",
  ]).cwd(link);
  await $`${process.execPath} ${expo} prebuild --platform android --no-install --clean`
    .cwd(mobile)
    .env({ ...process.env, EXPO_OFFLINE: "1", CI: "1" });
  await $`${gradle} assembleDebug --build-cache -PreactNativeArchitectures=${ANDROID_ABI}`.cwd(
    `${mobile}android`,
  );
} else if (platform === "ios") {
  await ubrn([
    "build",
    "ios",
    "--config",
    "ubrn.config.yaml",
    "--targets",
    IOS_TARGET,
    "--and-generate",
  ]).cwd(link);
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
        await Bun.sleep(1000);
      }
      throw new Error("the app never took its bundle");
    },
  };
}

async function logShot(name: string, png: string): Promise<void> {
  const jpg = png.replace(/\.png$/, ".jpg");
  await $`sips -Z ${LOGGED_SIDE} -s format jpeg -s formatOptions ${LOGGED_QUALITY} ${png} --out ${jpg}`
    .quiet()
    .nothrow();
  if (!(await Bun.file(jpg).exists())) {
    process.stdout.write(`probe ${name} missing\n`);
    return;
  }
  const logged = Buffer.from(await Bun.file(jpg).arrayBuffer());
  process.stdout.write(`shot ${name} ${logged.toString("base64")}\n`);
}

async function typedProbe(udid: string, asked: string): Promise<void> {
  const shots = `${mobile}shots/`;
  await $`xcrun simctl ui ${udid} appearance light`;
  await $`xcrun simctl ui ${udid} content_size ${IOS_TEXT}`;
  await $`xcrun simctl terminate ${udid} ${IOS_ID}`.nothrow();
  await $`xcrun simctl launch ${udid} ${IOS_ID} -dotoriSample ${`dotori://?sample=1${asked}`}`;
  await $`open -a Simulator`.nothrow();
  await Bun.sleep(SETTLE_MS);
  const bounds =
    await $`osascript -e ${'tell application "System Events" to tell process "Simulator" to get {position, size} of window 1'}`
      .nothrow()
      .text();
  process.stdout.write(`probe bounds ${bounds}\n`);
  await $`screencapture -x ${shots}mac-0.png`.nothrow();
  await logShot("probe-mac-0", `${shots}mac-0.png`);
  const [left = 0, top = 0, width = 0, height = 0] = bounds
    .split(",")
    .map((part) => Number(part.trim()));
  const clicker = `${shots}click.swift`;
  await Bun.write(
    clicker,
    [
      "import CoreGraphics",
      "import Foundation",
      "let a = CommandLine.arguments",
      "let p = CGPoint(x: Double(a[1])!, y: Double(a[2])!)",
      "for t in [CGEventType.leftMouseDown, CGEventType.leftMouseUp] {",
      "  CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)!.post(tap: .cghidEventTap)",
      "  usleep(150000)",
      "}",
    ].join("\n"),
  );
  const click = async (x: number, y: number) => {
    const out =
      await $`swift ${clicker} ${String(Math.round(left + width * x))} ${String(Math.round(top + height * y))}`
        .nothrow()
        .quiet();
    process.stdout.write(
      `probe click ${String(x)} ${String(y)} -> ${String(out.exitCode)} ${out.stderr.toString().slice(0, 300)}\n`,
    );
  };
  const typed = (words: string) =>
    `tell application "System Events" to keystroke "${words}"`;
  await $`osascript -e ${'tell application "Simulator" to activate'}`.nothrow();
  await Bun.sleep(2000);
  await click(0.5, 0.9);
  await Bun.sleep(3000);
  await $`screencapture -x ${shots}mac-f.png`.nothrow();
  await logShot("probe-mac-focus", `${shots}mac-f.png`);
  const steps = [
    typed(
      "This is a fairly long message that should wrap onto a second line and then a third line too",
    ),
  ];
  for (const step of steps) {
    const out = await $`osascript -e ${step}`.nothrow().quiet();
    process.stdout.write(
      `probe step ${step.slice(0, 60)} -> ${String(out.exitCode)} ${out.stderr.toString().slice(0, 200)}\n`,
    );
    await Bun.sleep(2000);
  }
  await $`xcrun simctl io ${udid} screenshot ${shots}typed.png`.nothrow();
  await logShot("probe-typed", `${shots}typed.png`);
  await $`screencapture -x ${shots}mac-1.png`.nothrow();
  await logShot("probe-mac-1", `${shots}mac-1.png`);
  await click(0.84, 0.9);
  await Bun.sleep(SETTLE_MS);
  await $`xcrun simctl io ${udid} screenshot ${shots}sent.png`.nothrow();
  await logShot("probe-sent", `${shots}sent.png`);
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
    { name: "chat", asked: talk.join(""), text: IOS_TEXT },
    { name: "wrap", asked: saying(WRAP_TALK), text: IOS_TEXT },
    {
      name: "long",
      asked: `&backlog=${String(LONG_RECORD)}`,
      text: IOS_TEXT,
    },
    {
      name: "device-ko",
      asked: "&silent=1",
      text: IOS_TEXT,
      languages: "(ko)",
    },
    { name: "wrap-big", asked: saying(WRAP_TALK), text: IOS_LARGER_TEXT },
    {
      name: "wrap-grew",
      asked: saying(WRAP_TALK),
      text: IOS_TEXT,
      resized: IOS_LARGER_TEXT,
    },
    {
      name: "wrap-shrank",
      asked: saying(WRAP_TALK),
      text: IOS_LARGER_TEXT,
      resized: IOS_TEXT,
    },
    ...IOS_PAGES.map(({ name, route, pc }) => ({
      name,
      asked: `&route=${encodeURIComponent(route)}${pc}`,
      text: IOS_TEXT,
    })),
    {
      name: "usage-big-text",
      asked: `&route=${encodeURIComponent("/usage")}`,
      text: IOS_BIG_TEXT,
    },
  ];
  try {
    for (const scheme of SCHEMES) {
      await $`xcrun simctl ui ${udid} appearance ${scheme}`;
      for (const { name, asked, text, languages, resized } of shots) {
        await $`xcrun simctl terminate ${udid} ${IOS_ID}`.nothrow();
        await $`xcrun simctl ui ${udid} content_size ${text}`;
        const before = built.count;
        const url = `dotori://?sample=1${asked}`;
        if (languages === undefined) {
          await $`xcrun simctl launch ${udid} ${IOS_ID} -dotoriSample ${url}`;
        } else {
          await $`xcrun simctl keychain ${udid} reset`;
          await $`xcrun simctl launch ${udid} ${IOS_ID} -dotoriSample ${url} -AppleLanguages ${languages}`;
        }
        await built.past(before);
        await Bun.sleep(SETTLE_MS);
        if (resized !== undefined) {
          await $`xcrun simctl ui ${udid} content_size ${resized}`;
          await Bun.sleep(SETTLE_MS);
        }
        const shot = `${mobile}shots/ios-${name}-${scheme}`;
        await $`xcrun simctl io ${udid} screenshot ${shot}.png`;
        await $`sips -Z ${LOGGED_SIDE} -s format jpeg -s formatOptions ${LOGGED_QUALITY} ${shot}.png --out ${shot}.jpg`.quiet();
        const logged = Buffer.from(await Bun.file(`${shot}.jpg`).arrayBuffer());
        process.stdout.write(
          `shot ios-${name}-${scheme} ${logged.toString("base64")}\n`,
        );
      }
    }
    await typedProbe(udid, saying(WRAP_TALK));
  } finally {
    await $`xcrun simctl ui ${udid} content_size ${IOS_TEXT}`;
  }
  bundler.kill();
  if (built.failures > 0) {
    throw new Error(`the app logged ${built.failures} errors on the simulator`);
  }
}
