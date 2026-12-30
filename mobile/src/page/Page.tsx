import type { ComponentProps, ReactNode } from "react";
import { SafeAreaView } from "react-native-safe-area-context";
import { GlassButton } from "../chat/GlassButton";
import { PageHead } from "../chat/PageHead";
import { useScheme } from "../theme";
import { pageSheets } from "./look";

const UNDER_LIST = ["top"] as const;
const ABOVE_EDGE = ["top", "bottom"] as const;

type Side = Omit<ComponentProps<typeof GlassButton>, "scheme">;

export function Page({
  testID,
  title,
  side = null,
  aboveEdge = false,
  children,
}: {
  readonly testID: string;
  readonly title: string;
  readonly side?: Side | null;
  readonly aboveEdge?: boolean;
  readonly children: ReactNode;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  return (
    <SafeAreaView
      testID={testID}
      edges={aboveEdge ? ABOVE_EDGE : UNDER_LIST}
      style={styles.screen}
    >
      <PageHead title={title}>
        {side === null ? null : (
          <GlassButton
            testID={side.testID}
            label={side.label}
            icon={side.icon}
            scheme={scheme}
            onPress={side.onPress}
          />
        )}
      </PageHead>
      {children}
    </SafeAreaView>
  );
}
