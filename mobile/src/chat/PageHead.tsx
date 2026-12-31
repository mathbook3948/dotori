import { useRoute, useRouter } from "expo-router";
import { useNavigationState } from "expo-router/react-navigation";
import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { tick } from "../feel";
import { HEAD_FADE, pageSheets } from "../page/look";
import { useWide } from "../room";
import { placed, useScheme } from "../theme";
import { GlassButton } from "./GlassButton";
import { words } from "../words";

function useOverChat(): boolean {
  const { key } = useRoute();
  return useNavigationState(({ routes }) => routes[1]?.key === key);
}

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
  const wide = useWide();
  const leaves = useOverChat() && wide;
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
        label={leaves ? words.close : words.back}
        icon={leaves ? "close" : "chevron-back"}
        scheme={scheme}
        onPress={back}
      />
      <View style={styles.headSide}>{children}</View>
    </View>
  );
}
