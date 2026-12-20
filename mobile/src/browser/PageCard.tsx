import { useRouter } from "expo-router";
import { Image, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { keptTogether } from "../chat/keep";
import { moving, type Sheet } from "../chat/look";
import { words } from "../words";
import type { PageAsk, Picture } from "./screen";
import { BROWSER } from "./where";
import { browser } from ".";

export function PageCard({
  asked,
  picture,
  styles,
}: {
  readonly asked: PageAsk;
  readonly picture: Picture | null;
  readonly styles: Sheet;
}) {
  const router = useRouter();

  function later() {
    tick();
    browser.askLater();
  }

  function open() {
    tick();
    router.navigate(BROWSER);
  }

  return (
    <Animated.View testID="page-card" style={[styles.askOpen, moving.entering]}>
      <Text style={styles.formTitle}>{words.finishInBrowser}</Text>
      <Text style={styles.askValue}>{keptTogether(asked.text)}</Text>
      <Pressable
        testID="page-preview"
        accessibilityRole="button"
        accessibilityLabel={words.openBrowser}
        onPress={open}
        style={styles.page}
      >
        {picture === null ? null : (
          <Image
            source={{ uri: picture.uri }}
            resizeMode="contain"
            style={styles.pageImage}
          />
        )}
      </Pressable>
      <View style={styles.askButtons}>
        <Pressable
          testID="page-later"
          accessibilityRole="button"
          onPress={later}
          style={styles.declineButton}
        >
          <Text style={styles.declineText}>{words.later}</Text>
        </Pressable>
        <Pressable
          testID="page-open"
          accessibilityRole="button"
          onPress={open}
          style={styles.allowButton}
        >
          <Text style={styles.allowText}>{words.openBrowser}</Text>
        </Pressable>
      </View>
    </Animated.View>
  );
}
