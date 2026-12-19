import { type ConfigPlugin, withProjectBuildGradle } from "expo/config-plugins";

export const OBJECT_PATH_MAX = 250;

export const MARK = "dotori: CMake shortens object paths";

const ROOT_PLUGIN_THAT_EVALUATES_THE_APP = /^apply plugin:/m;

export function withCmakeIn(gradle: string): string {
  if (gradle.includes(MARK)) {
    return gradle;
  }
  const at = gradle.search(ROOT_PLUGIN_THAT_EVALUATES_THE_APP);
  if (at < 0) {
    throw new Error(
      "android/build.gradle applies no plugin to put the CMake block before",
    );
  }
  const block = `// ${MARK} past ${OBJECT_PATH_MAX} characters, as it does for Windows targets, so an Android build on Windows stays under its 260-character limit. It comes before the root plugins, which evaluate :app on the spot.
subprojects { project ->
    ["com.android.application", "com.android.library"].each { id ->
        project.plugins.withId(id) {
            project.android.defaultConfig.externalNativeBuild.cmake.arguments "-DCMAKE_OBJECT_PATH_MAX=${OBJECT_PATH_MAX}"
        }
    }
}

`;
  return gradle.slice(0, at) + block + gradle.slice(at);
}

const withCmake: ConfigPlugin = (config) =>
  withProjectBuildGradle(config, (gradle) => {
    gradle.modResults.contents = withCmakeIn(gradle.modResults.contents);
    return gradle;
  });

export default withCmake;
