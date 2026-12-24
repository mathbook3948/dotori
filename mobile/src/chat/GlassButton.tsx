import { Ionicons } from "@expo/vector-icons";
import type { ComponentRef, RefObject } from "react";
import { Pressable, type View } from "react-native";
import { palettes, type Scheme } from "../theme";
import { Glass } from "./Glass";
import { ICON, sheets } from "./look";

export function GlassButton({
  testID,
  label,
  icon,
  scheme,
  onPress,
  expanded,
  behind,
}: {
  readonly testID: string;
  readonly label: string;
  readonly icon: keyof typeof Ionicons.glyphMap;
  readonly scheme: Scheme;
  readonly onPress: () => void;
  readonly expanded?: boolean;
  readonly behind?: RefObject<ComponentRef<typeof View> | null>;
}) {
  const styles = sheets[scheme];
  return (
    <Glass
      styles={styles}
      scheme={scheme}
      shape="roundButton"
      interactive
      behind={behind}
      testID={`${testID}-glass`}
    >
      <Pressable
        testID={testID}
        accessibilityRole="button"
        accessibilityLabel={label}
        accessibilityState={expanded === undefined ? {} : { expanded }}
        onPress={onPress}
        style={styles.roundPress}
      >
        <Ionicons name={icon} size={ICON} color={palettes[scheme].text} />
      </Pressable>
    </Glass>
  );
}
