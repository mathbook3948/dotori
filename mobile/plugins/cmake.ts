import { type ConfigPlugin, withProjectBuildGradle } from "expo/config-plugins";

export const OBJECT_PATH_MAX = 250;

export const MARK = "dotori: CMake shortens object paths";

export function withCmakeIn(gradle: string): string {
  if (gradle.includes(MARK)) {
    return gradle;
  }
  return `${gradle.trimEnd()}

// ${MARK} past ${OBJECT_PATH_MAX} characters, as it does for Windows targets, so an Android build on Windows stays under its 260-character limit.
subprojects { project ->
    ["com.android.application", "com.android.library"].each { id ->
        project.plugins.withId(id) {
            project.android.defaultConfig.externalNativeBuild.cmake.arguments "-DCMAKE_OBJECT_PATH_MAX=${OBJECT_PATH_MAX}"
        }
    }
}
`;
}

const withCmake: ConfigPlugin = (config) =>
  withProjectBuildGradle(config, (gradle) => {
    gradle.modResults.contents = withCmakeIn(gradle.modResults.contents);
    return gradle;
  });

export default withCmake;
