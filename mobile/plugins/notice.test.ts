import { expect, test } from "bun:test";
import { cpSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { IOSConfig } from "expo/config-plugins";
import {
  addNoticeTarget,
  entitlementsOf,
  sharedFirst,
  sharedGroup,
  TARGET,
  type Project,
} from "./notice";

const BUNDLE = "io.github.mathbook3948.dotori";

const VERSIONS = { bundle: BUNDLE, version: "1.0.0", build: "1" };

const FIXTURE = fileURLToPath(
  new URL("./notice/dotori.pbxproj", import.meta.url),
);

function project(): Project & { readonly writeSync: () => string } {
  const root = mkdtempSync(join(tmpdir(), "dotori-notice-"));
  cpSync(FIXTURE, join(root, "ios", "dotori.xcodeproj", "project.pbxproj"));
  return IOSConfig.XcodeUtils.getPbxproj(root);
}

test("the app gets a notification service extension that is built, embedded and signed with the shared keychain", () => {
  const read = project();
  addNoticeTarget(read, VERSIONS);
  const written = read.writeSync();

  expect(written).toContain(`${TARGET}.appex`);
  expect(written).toContain("com.apple.product-type.app-extension");
  expect(written).toContain("NotificationService.swift in Sources");
  expect(written).toContain("Sealed.swift in Sources");
  expect(written).toContain(`PRODUCT_BUNDLE_IDENTIFIER = "${BUNDLE}.notice"`);
  expect(written).toContain(
    `CODE_SIGN_ENTITLEMENTS = "${TARGET}/${TARGET}.entitlements"`,
  );
  expect(written).toContain("IPHONEOS_DEPLOYMENT_TARGET = 16.4");
  expect(written).toMatch(
    /DotoriNotice\.appex in Copy Files[^}]*dstSubfolderSpec = 13;/s,
  );
  expect(written).toContain("isa = PBXTargetDependency");
});

test("the extension is added once however often the project is written", () => {
  const read = project();
  addNoticeTarget(read, VERSIONS);
  const once = read.writeSync();
  addNoticeTarget(read, VERSIONS);
  expect(read.writeSync()).toBe(once);
});

test("the shared keychain group comes first, so the app keeps its items where the extension reads them", () => {
  const shared = sharedGroup(BUNDLE);
  expect(sharedFirst(undefined, BUNDLE)).toEqual([shared]);
  expect(sharedFirst(["$(AppIdentifierPrefix)other", shared], BUNDLE)).toEqual([
    shared,
    "$(AppIdentifierPrefix)other",
  ]);
  expect(entitlementsOf(BUNDLE)).toContain(`<string>${shared}</string>`);
});
