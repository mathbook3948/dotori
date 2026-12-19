import { $ } from "bun";
import { parseArgs } from "node:util";

const mobile = new URL("..", import.meta.url).pathname;
const link = `${mobile}link/`;
const ubrn = `${mobile}node_modules/.bin/ubrn`;
const expo = `${mobile}node_modules/.bin/expo`;

const ANDROID_ABI = "arm64-v8a";
const IOS_TARGET = "aarch64-apple-ios-sim";
const IOS_ARCH = "arm64";

const { positionals } = parseArgs({
  args: Bun.argv.slice(2),
  allowPositionals: true,
});
const platform = positionals[0];

if (platform === "android") {
  await $`${ubrn} build android --config ubrn.config.yaml --targets ${ANDROID_ABI} --and-generate`.cwd(
    link,
  );
  await $`${expo} prebuild --platform android --no-install --clean`
    .cwd(mobile)
    .env({ ...process.env, EXPO_OFFLINE: "1", CI: "1" });
  await $`./gradlew assembleDebug -PreactNativeArchitectures=${ANDROID_ABI}`.cwd(
    `${mobile}android`,
  );
} else if (platform === "ios") {
  await $`${ubrn} build ios --config ubrn.config.yaml --targets ${IOS_TARGET} --and-generate`.cwd(
    link,
  );
  await $`${expo} prebuild --platform ios --no-install --clean`
    .cwd(mobile)
    .env({ ...process.env, EXPO_OFFLINE: "1", CI: "1" });
  await $`pod install`.cwd(`${mobile}ios`);
  await $`xcodebuild -workspace ios/dotori.xcworkspace -scheme dotori -configuration Debug -sdk iphonesimulator -destination generic/platform=iOS\ Simulator ARCHS=${IOS_ARCH} CODE_SIGNING_ALLOWED=NO build`.cwd(
    mobile,
  );
} else {
  process.stderr.write("usage: bun tools/device.ts android|ios\n");
  process.exit(1);
}
