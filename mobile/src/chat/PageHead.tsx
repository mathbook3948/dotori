import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import type { ReactNode } from "react";
import { Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { ICON, type Sheet } from "./look";

export function PageHead({
  title,
  styles,
  scheme,
  children,
}: {
  readonly title: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly children?: ReactNode;
}) {
  const router = useRouter();

  function back() {
    tick();
    router.back();
  }

  return (
    <View style={styles.pageHead}>
      <Pressable
        testID="back"
        accessibilityRole="button"
        accessibilityLabel={words.back}
        onPress={back}
        style={styles.pageBack}
      >
        <Ionicons
          name="chevron-back"
          size={ICON}
          color={palettes[scheme].text}
        />
      </Pressable>
      <Text
        accessibilityRole="header"
        numberOfLines={1}
        style={styles.pageTitle}
      >
        {title}
      </Text>
      {children}
    </View>
  );
}
