import type { ReactNode } from "react";
import { SafeAreaView } from "react-native-safe-area-context";
import { PageHead } from "../chat/PageHead";
import { useScheme } from "../theme";
import { pageSheets } from "./look";

export function Page({
  testID,
  title,
  children,
}: {
  readonly testID: string;
  readonly title: string;
  readonly children: ReactNode;
}) {
  const styles = pageSheets[useScheme()];
  return (
    <SafeAreaView
      testID={testID}
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={title} />
      {children}
    </SafeAreaView>
  );
}
