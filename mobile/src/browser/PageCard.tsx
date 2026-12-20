import { Image, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { keptTogether } from "../chat/keep";
import { moving, type Sheet } from "../chat/look";
import { words } from "../words";
import type { PageAsk, Picture } from "./screen";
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
  function later() {
    tick();
    browser.askLater();
  }

  return (
    <Animated.View testID="page-card" style={[styles.askOpen, moving.entering]}>
      <Text style={styles.formTitle}>{words.finishInBrowser}</Text>
      <Text style={styles.askValue}>{keptTogether(asked.text)}</Text>
      <View testID="page-preview" style={styles.page}>
        {picture === null ? null : (
          <Image
            source={{ uri: picture.uri }}
            resizeMode="contain"
            style={styles.pageImage}
          />
        )}
      </View>
      <Text style={styles.askNote}>{keptTogether(words.finishOnPc)}</Text>
      <View style={styles.askButtons}>
        <Pressable
          testID="page-later"
          accessibilityRole="button"
          onPress={later}
          style={styles.declineButton}
        >
          <Text style={styles.declineText}>{words.later}</Text>
        </Pressable>
      </View>
    </Animated.View>
  );
}
