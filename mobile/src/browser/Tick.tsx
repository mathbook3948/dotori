import { Ionicons } from "@expo/vector-icons";
import { Pressable, Text, View } from "react-native";
import { inkOn, palettes, type Scheme } from "../theme";
import { ICON_SMALL, type Sheet } from "../chat/look";

export function Tick({
  testID,
  label,
  on,
  muted,
  onPress,
  styles,
  scheme,
}: {
  readonly testID: string;
  readonly label: string;
  readonly on: boolean;
  readonly muted: boolean;
  readonly onPress: () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <Pressable
      testID={testID}
      role="checkbox"
      aria-checked={on}
      onPress={onPress}
      style={styles.tickRow}
    >
      {on ? (
        <View style={styles.tickOn}>
          <Ionicons
            name="checkmark"
            size={ICON_SMALL}
            color={inkOn(palettes[scheme], palettes[scheme].primary)}
          />
        </View>
      ) : (
        <View style={styles.tickOff} />
      )}
      <Text style={muted ? styles.tickNote : styles.tickText}>{label}</Text>
    </Pressable>
  );
}
