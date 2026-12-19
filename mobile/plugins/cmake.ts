import { type ConfigPlugin, withProjectBuildGradle } from "expo/config-plugins";

export const CMAKE = "3.31.6";

export const MARK = "dotori: every native build uses CMake";

export function withCmakeIn(gradle: string): string {
  if (gradle.includes(MARK)) {
    return gradle;
  }
  return `${gradle.trimEnd()}

// ${MARK} ${CMAKE}, whose ninja reads paths past 260 characters on Windows.
subprojects { project ->
    ["com.android.application", "com.android.library"].each { id ->
        project.plugins.withId(id) {
            project.android.externalNativeBuild.cmake.version = "${CMAKE}"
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
