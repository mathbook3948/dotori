import { useRouter } from "expo-router";
import { Image, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { CardButton } from "../chat/CardButton";
import { keptTogether } from "../chat/keep";
import type { Sheet } from "../chat/look";
import { moving } from "../chat/motion";
import { useWide } from "../room";
import { words } from "../words";
import type { PageAsk, Picture } from "./screen";
import { BROWSER } from "./where";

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
  const wide = useWide();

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
      <View style={wide ? null : styles.askButtons}>
        <CardButton
          testID="page-open"
          label={words.openBrowser}
          look="main"
          styles={styles}
          onPress={open}
        />
      </View>
    </Animated.View>
  );
}
