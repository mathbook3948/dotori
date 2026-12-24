import { View } from "react-native";
import Animated from "react-native-reanimated";
import { words } from "../words";
import type { Sheet } from "./look";
import { moving } from "./motion";

export function Thinking({
  shown,
  styles,
}: {
  readonly shown: boolean;
  readonly styles: Sheet;
}) {
  if (!shown) {
    return null;
  }
  return (
    <Animated.View style={[styles.assistantRow, moving.entering]}>
      <View
        testID="thinking"
        accessibilityRole="progressbar"
        accessibilityLabel={words.thinking}
        style={styles.thinking}
      >
        <Animated.View style={[styles.dots, moving.breathing]}>
          <View style={styles.dot} />
          <View style={styles.dot} />
          <View style={styles.dot} />
        </Animated.View>
      </View>
    </Animated.View>
  );
}
