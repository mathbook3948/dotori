import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  type ConfigPlugin,
  withDangerousMod,
  withEntitlementsPlist,
  withXcodeProject,
} from "expo/config-plugins";

export const TARGET = "DotoriNotice";

export const SHARED_SUFFIX = "shared";

const SOURCES = ["NotificationService.swift", "Sealed.swift"];

const PLIST = "Info.plist";

const ENTITLEMENTS = `${TARGET}.entitlements`;

const KEYCHAIN = "keychain-access-groups";

export function sharedGroup(bundle: string): string {
  return `$(AppIdentifierPrefix)${bundle}.${SHARED_SUFFIX}`;
}

export function entitlementsOf(bundle: string): string {
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>${KEYCHAIN}</key>
	<array>
		<string>${sharedGroup(bundle)}</string>
	</array>
</dict>
</plist>
`;
}

export function sharedFirst(groups: unknown, bundle: string): string[] {
  const shared = sharedGroup(bundle);
  const kept = Array.isArray(groups)
    ? groups.filter(
        (group): group is string =>
          typeof group === "string" && group !== shared,
      )
    : [];
  return [shared, ...kept];
}

type Settings = Record<string, unknown>;

type Configuration = { readonly buildSettings: Settings };

export type Project = {
  readonly hash: {
    readonly project: { readonly objects: Record<string, unknown> };
  };
  readonly pbxTargetByName: (name: string) => unknown;
  readonly getFirstTarget: () => {
    readonly firstTarget: { readonly buildConfigurationList: string };
  };
  readonly pbxXCConfigurationList: () => Record<
    string,
    { readonly buildConfigurations: readonly { readonly value: string }[] }
  >;
  readonly pbxXCBuildConfigurationSection: () => Record<
    string,
    Configuration | string
  >;
  readonly addTarget: (
    name: string,
    type: string,
    subfolder: string,
  ) => { readonly uuid: string };
  readonly addPbxGroup: (
    files: string[],
    name: string,
    path: string,
  ) => { readonly uuid: string };
  readonly getFirstProject: () => {
    readonly firstProject: { readonly mainGroup: string };
  };
  readonly getPBXGroupByKey: (
    key: string,
  ) => { readonly children: { value: string; comment: string }[] } | undefined;
  readonly addBuildPhase: (
    files: string[],
    type: string,
    comment: string,
    target: string,
  ) => unknown;
};

export type Versions = {
  readonly bundle: string;
  readonly version: string;
  readonly build: string;
};

function quoted(value: string): string {
  return `"${value}"`;
}

function mainSetting(project: Project, name: string): unknown {
  const main = project.getFirstTarget().firstTarget;
  const list = project.pbxXCConfigurationList()[main.buildConfigurationList];
  const first = list?.buildConfigurations[0]?.value;
  const configuration =
    first === undefined
      ? undefined
      : project.pbxXCBuildConfigurationSection()[first];
  return typeof configuration === "object"
    ? configuration.buildSettings[name]
    : undefined;
}

export function addNoticeTarget(project: Project, versions: Versions) {
  if (
    project.pbxTargetByName(TARGET) !== null ||
    project.pbxTargetByName(quoted(TARGET)) !== null
  ) {
    return;
  }
  const objects = project.hash.project.objects;
  objects["PBXTargetDependency"] ??= {};
  objects["PBXContainerItemProxy"] ??= {};
  const deployment = mainSetting(project, "IPHONEOS_DEPLOYMENT_TARGET");
  const team = mainSetting(project, "DEVELOPMENT_TEAM");
  const target = project.addTarget(TARGET, "app_extension", TARGET);
  const group = project.addPbxGroup(
    [...SOURCES, PLIST, ENTITLEMENTS],
    TARGET,
    TARGET,
  );
  const mainGroup = project.getFirstProject().firstProject.mainGroup;
  project.getPBXGroupByKey(mainGroup)?.children.push({
    value: group.uuid,
    comment: TARGET,
  });
  project.addBuildPhase(
    SOURCES,
    "PBXSourcesBuildPhase",
    "Sources",
    target.uuid,
  );
  project.addBuildPhase([], "PBXResourcesBuildPhase", "Resources", target.uuid);
  project.addBuildPhase(
    [],
    "PBXFrameworksBuildPhase",
    "Frameworks",
    target.uuid,
  );
  const configurations = project.pbxXCBuildConfigurationSection();
  for (const configuration of Object.values(configurations)) {
    if (
      typeof configuration !== "object" ||
      configuration.buildSettings["PRODUCT_NAME"] !== quoted(TARGET)
    ) {
      continue;
    }
    Object.assign(configuration.buildSettings, {
      INFOPLIST_FILE: quoted(`${TARGET}/${PLIST}`),
      CODE_SIGN_ENTITLEMENTS: quoted(`${TARGET}/${ENTITLEMENTS}`),
      PRODUCT_BUNDLE_IDENTIFIER: quoted(`${versions.bundle}.notice`),
      MARKETING_VERSION: versions.version,
      CURRENT_PROJECT_VERSION: versions.build,
      SWIFT_VERSION: "5.0",
      TARGETED_DEVICE_FAMILY: quoted("1,2"),
      CODE_SIGN_STYLE: "Automatic",
      GENERATE_INFOPLIST_FILE: "NO",
      APPLICATION_EXTENSION_API_ONLY: "YES",
      ...(deployment === undefined
        ? {}
        : { IPHONEOS_DEPLOYMENT_TARGET: deployment }),
      ...(team === undefined ? {} : { DEVELOPMENT_TEAM: team }),
    });
  }
}

const withNotice: ConfigPlugin = (config) => {
  const bundle = config.ios?.bundleIdentifier;
  if (bundle === undefined) {
    throw new Error("app.json names no iOS bundle identifier");
  }
  const versions: Versions = {
    bundle,
    version: config.version ?? "1.0.0",
    build: config.ios?.buildNumber ?? "1",
  };
  const shared = withEntitlementsPlist(config, (entitlements) => {
    entitlements.modResults[KEYCHAIN] = sharedFirst(
      entitlements.modResults[KEYCHAIN],
      bundle,
    );
    return entitlements;
  });
  const written = withDangerousMod(shared, [
    "ios",
    (mod) => {
      const here = join(mod.modRequest.projectRoot, "plugins", "notice");
      const folder = join(mod.modRequest.platformProjectRoot, TARGET);
      mkdirSync(folder, { recursive: true });
      for (const file of [...SOURCES, PLIST]) {
        copyFileSync(join(here, file), join(folder, file));
      }
      writeFileSync(join(folder, ENTITLEMENTS), entitlementsOf(bundle));
      return mod;
    },
  ]);
  return withXcodeProject(written, (mod) => {
    addNoticeTarget(mod.modResults, versions);
    return mod;
  });
};

export default withNotice;
