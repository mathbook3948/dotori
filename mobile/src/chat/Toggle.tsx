import { Pressable, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import type { Sheet } from "./look";
import { moving } from "./motion";

const REACH = 8;

export function Toggle({
  id,
  label,
  on,
  onTurn,
  styles,
}: {
  readonly id: string;
  readonly label: string;
  readonly on: boolean;
  readonly onTurn: (on: boolean) => void;
  readonly styles: Sheet;
}) {
  function pressed() {
    tick();
    onTurn(!on);
  }

  return (
    <Pressable
      testID={id}
      role="switch"
      aria-checked={on}
      accessibilityLabel={label}
      hitSlop={REACH}
      onPress={pressed}
    >
      <View style={styles.toggle}>
        <Animated.View
          style={[styles.toggleLit, on ? moving.litOn : moving.litOff]}
        />
        <Animated.View
          style={[styles.toggleKnob, on ? moving.knobOn : moving.knobOff]}
        />
      </View>
    </Pressable>
  );
}
