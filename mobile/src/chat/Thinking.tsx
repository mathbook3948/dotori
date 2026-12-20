import { View } from "react-native";
import Animated from "react-native-reanimated";
import { words } from "../words";
import { moving, type Sheet } from "./look";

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
    <Animated.View
      testID="thinking"
      accessibilityRole="progressbar"
      accessibilityLabel={words.thinking}
      style={[styles.thinking, moving.entering]}
    >
      <Animated.View style={[styles.dots, moving.breathing]}>
        <View style={styles.dot} />
        <View style={styles.dot} />
        <View style={styles.dot} />
      </Animated.View>
    </Animated.View>
  );
}
