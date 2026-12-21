import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import type { ReactNode } from "react";
import { Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import { PAGE_ICON, pageSheets } from "../page/look";
import { palettes, useScheme } from "../theme";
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

  function back() {
    tick();
    router.back();
  }

  return (
    <View style={styles.head}>
      <Text
        testID="page-title"
        accessibilityRole="header"
        numberOfLines={1}
        style={styles.headTitle}
      >
        {title}
      </Text>
      <Pressable
        testID="back"
        accessibilityRole="button"
        accessibilityLabel={words.back}
        onPress={back}
        style={styles.headButton}
      >
        <Ionicons
          name="chevron-back"
          size={PAGE_ICON}
          color={palettes[scheme].text}
        />
      </Pressable>
      <View style={styles.headSide}>{children}</View>
    </View>
  );
}
