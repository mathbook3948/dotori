import { useRouter } from "expo-router";
import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { tick } from "../feel";
import { HEAD_FADE, pageSheets } from "../page/look";
import { placed, useScheme } from "../theme";
import { GlassButton } from "./GlassButton";
import { words } from "../words";

export function PageHead({
  title,
  children,
}: {
  readonly title: string;
  readonly children?: ReactNode;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const router = useRouter();
  const { top } = useSafeAreaInsets();

  function back() {
    tick();
    router.back();
  }

  return (
    <View pointerEvents="box-none" style={styles.head}>
      <View
        pointerEvents="none"
        style={[
          styles.headFade,
          placed({ top: -top, height: top + HEAD_FADE }),
        ]}
      />
      <Text
        testID="page-title"
        accessibilityRole="header"
        numberOfLines={1}
        style={styles.headTitle}
      >
        {title}
      </Text>
      <GlassButton
        testID="back"
        label={words.back}
        icon="chevron-back"
        scheme={scheme}
        onPress={back}
      />
      <View style={styles.headSide}>{children}</View>
    </View>
  );
}
