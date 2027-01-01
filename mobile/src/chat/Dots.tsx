import { View } from "react-native";
import Animated from "react-native-reanimated";
import { words } from "../words";
import type { Sheet } from "./look";
import { moving } from "./motion";

export function Dots({ styles }: { readonly styles: Sheet }) {
  return (
    <Animated.View
      accessibilityRole="progressbar"
      accessibilityLabel={words.thinking}
      style={[styles.dots, moving.breathing]}
    >
      <View style={styles.dot} />
      <View style={styles.dot} />
      <View style={styles.dot} />
    </Animated.View>
  );
}
